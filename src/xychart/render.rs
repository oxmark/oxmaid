//! XY chart rendering, after Mermaid 12.3's `xychartRenderer.ts` and its
//! `chartBuilder` (orchestrator, axes, plots, title and legend).

use crate::browser_math::BrowserMath;
use std::f64::consts::PI;

use super::{Domain, Orientation, PlotKind, Position, XYChart};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::source::decode_entity_markers;
use crate::styles::{stylesheet, user_styles, StyleOptions};
use crate::text::arial_bbox_width;
use crate::theme::{Theme, V};
use crate::RenderOptions;

/// `XYChartAxisConfig`, with Mermaid's defaults.
struct AxisConfig {
    show_label: bool,
    label_font_size: f64,
    label_padding: f64,
    show_title: bool,
    title_font_size: f64,
    title_padding: f64,
    show_tick: bool,
    tick_length: f64,
    tick_width: f64,
    show_axis_line: bool,
    axis_line_width: f64,
    label_rotation: f64,
    /// The chart's screen scale (see [`Config::screen_scale`]).
    screen_scale: f64,
}

/// `XYChartConfig`, with Mermaid's defaults.
struct Config {
    width: f64,
    height: f64,
    title_font_size: f64,
    title_padding: f64,
    show_data_label: bool,
    show_data_label_outside_bar: bool,
    show_title: bool,
    show_legend: bool,
    legend_font_size: f64,
    legend_padding: f64,
    x_axis: AxisConfig,
    y_axis: AxisConfig,
    horizontal: bool,
    plot_reserved_space_percent: f64,
    /// The scale of the chart on the oracle page: the SVG is `width: 100%`
    /// with a `max-width` of its width, in a 1264px wide container, and
    /// Mermaid divides the texts' screen boxes by it.
    screen_scale: f64,
}

/// The oracle page's content width: a 1280px viewport with 8px body margins.
const CONTAINER_WIDTH: f64 = 1264.0;

impl Config {
    fn new(chart: &XYChart) -> Self {
        let raw = chart.config.raw.as_ref();
        let get = |key: &str| raw.and_then(|r| r.path(&format!("xyChart.{key}")));
        let num = |key: &str, d: f64| get(key).and_then(Value::as_f64).unwrap_or(d);
        let flag = |key: &str, d: bool| get(key).and_then(Value::as_bool).unwrap_or(d);
        let width = num("width", 700.0);
        let screen_scale = if width > CONTAINER_WIDTH {
            CONTAINER_WIDTH / width
        } else {
            1.0
        };
        let axis = |name: &str| {
            let num = |key: &str, d: f64| num(&format!("{name}.{key}"), d);
            let flag = |key: &str, d: bool| flag(&format!("{name}.{key}"), d);
            AxisConfig {
                show_label: flag("showLabel", true),
                label_font_size: num("labelFontSize", 14.0),
                label_padding: num("labelPadding", 5.0),
                show_title: flag("showTitle", true),
                title_font_size: num("titleFontSize", 16.0),
                title_padding: num("titlePadding", 5.0),
                show_tick: flag("showTick", true),
                tick_length: num("tickLength", 5.0),
                tick_width: num("tickWidth", 2.0),
                show_axis_line: flag("showAxisLine", true),
                axis_line_width: num("axisLineWidth", 2.0),
                label_rotation: num("labelRotation", 0.0),
                screen_scale,
            }
        };
        Config {
            width,
            height: num("height", 500.0),
            title_font_size: num("titleFontSize", 20.0),
            title_padding: num("titlePadding", 10.0),
            show_data_label: flag("showDataLabel", false),
            show_data_label_outside_bar: flag("showDataLabelOutsideBar", false),
            show_title: flag("showTitle", true),
            show_legend: flag("showLegend", true),
            legend_font_size: num("legendFontSize", 14.0),
            legend_padding: num("legendPadding", 10.0),
            x_axis: axis("xAxis"),
            y_axis: axis("yAxis"),
            horizontal: chart.orientation == Orientation::Horizontal,
            plot_reserved_space_percent: num("plotReservedSpacePercent", 50.0),
            screen_scale,
        }
    }
}

/// `XYChartThemeConfig`: the default theme's `xyChart` variables with the
/// current theme's merged over them (`cleanAndMerge`).
struct ThemeConfig {
    vars: V,
}

impl ThemeConfig {
    fn new(theme: &Theme) -> Self {
        let defaults = Theme::compute("default", None).expect("default theme");
        ThemeConfig {
            vars: merge(defaults.get("xyChart"), theme.get("xyChart")),
        }
    }

    fn get(&self, key: &str) -> String {
        self.vars.get(key).to_js_string()
    }
}

/// `cleanAndMerge(a, b)`: `b` deep-merged over `a`, undefined values skipped.
fn merge(a: V, b: V) -> V {
    match (a, b) {
        (V::Obj(a), V::Obj(b)) => {
            let mut out: Vec<(String, V)> = (*a).clone();
            for (k, v) in b.iter() {
                if matches!(v, V::Undef) {
                    continue;
                }
                match out.iter_mut().find(|(x, _)| x == k) {
                    Some(slot) => slot.1 = merge(slot.1.clone(), v.clone()),
                    None => out.push((k.clone(), v.clone())),
                }
            }
            V::Obj(out.into())
        }
        (a, V::Undef) => a,
        (_, b) => b,
    }
}

/// `TextDimensionCalculatorWithFont.getMaxDimension`: the largest
/// `getBoundingClientRect` of each text in a `<tspan>`, set in Arial
/// (Liberation Sans, the fallback of Mermaid's Trebuchet MS) at `size`.
fn max_dimension<S: AsRef<str>>(texts: &[S], size: f64, scale: f64) -> (f64, f64) {
    let (mut width, mut height) = (0.0_f64, 0.0_f64);
    for t in texts {
        let (w, h) = tspan_rect(t.as_ref(), size * scale);
        let (w, h) = (w / scale, h / scale);
        width = width.max(w);
        height = height.max(h);
    }
    (width, height)
}

/// The size `getBoundingClientRect` reports for a `<tspan y="0.9em"
/// dy="1em">` of the oracle page's hidden group (at page offset 8, 8): the
/// edges are single-precision page coordinates, so the size picks up their
/// rounding.
fn tspan_rect(text: &str, size: f64) -> (f64, f64) {
    use crate::font_metrics_svg as m;
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let width = arial_bbox_width(text, size);
    let s = size / 2048.0;
    let mut top = -(m::ARIAL_ASCENT * s).round();
    let mut bottom = (m::ARIAL_DESCENT * s).round();
    for c in text.chars() {
        if let Some(&(y_min, y_max)) = (c as u32)
            .checked_sub(32)
            .and_then(|i| m::ARIAL_EXTENT.get(i as usize))
        {
            if y_min != 0 || y_max != 0 {
                top = top.min((-f64::from(y_max) * s).floor());
                bottom = bottom.max((-f64::from(y_min) * s).ceil());
            }
        }
    }
    if text.chars().all(|c| c == ' ') {
        bottom = top;
    }
    // Chromium's single-precision layout: `0.9em + 1em - ascent + 8`.
    let size32 = size as f32;
    let y = 0.9_f32 * size32 + size32 + top as f32 + 8.0;
    let height = f64::from(y + (bottom - top) as f32) - f64::from(y);
    (f64::from(8.0 + width as f32) - 8.0, height)
}

#[derive(Default, Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AxisPosition {
    Left,
    Bottom,
    Top,
}

enum Scale {
    /// A d3 `scaleBand` over the categories (duplicates collapse).
    Band {
        categories: Vec<String>,
        unique: Vec<String>,
    },
    /// A d3 `scaleLinear` over `[min, max]`.
    Linear { domain: [f64; 2] },
}

/// What Mermaid's renderer draws: a list of shapes, each in a nested group.
enum Shape {
    Rect(Vec<RectElem>),
    Text(Vec<TextElem>),
    Path(Vec<PathElem>),
}

struct Drawable {
    groups: Vec<String>,
    shape: Shape,
}

struct RectElem {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    fill: String,
    stroke_width: f64,
    stroke_fill: String,
}

struct TextElem {
    x: f64,
    y: f64,
    text: String,
    fill: String,
    vertical_top: bool,
    horizontal: &'static str,
    font_size: f64,
    rotation: f64,
}

struct PathElem {
    path: String,
    fill: Option<String>,
    stroke_width: f64,
    stroke_fill: String,
}

fn drawable(groups: &[&str], shape: Shape) -> Drawable {
    Drawable {
        groups: groups.iter().map(|s| s.to_string()).collect(),
        shape,
    }
}

/// Mermaid's `BaseAxis` with its `BandAxis` and `LinearAxis` subclasses.
struct Axis<'a> {
    config: &'a AxisConfig,
    title: String,
    scale: Scale,
    title_color: String,
    label_color: String,
    tick_color: String,
    line_color: String,
    rect: Rect,
    position: AxisPosition,
    range: [f64; 2],
    show_title: bool,
    show_label: bool,
    show_tick: bool,
    show_axis_line: bool,
    outer_padding: f64,
    title_text_height: f64,
    rotation: f64,
}

impl<'a> Axis<'a> {
    fn new(
        domain: &Domain,
        title: &str,
        config: &'a AxisConfig,
        theme: &ThemeConfig,
        prefix: &str,
    ) -> Self {
        let scale = match domain {
            Domain::Categories(categories) => {
                let mut unique: Vec<String> = Vec::new();
                for c in categories {
                    if !unique.contains(c) {
                        unique.push(c.clone());
                    }
                }
                Scale::Band {
                    categories: categories.clone(),
                    unique,
                }
            }
            Domain::Range { min, max } => Scale::Linear {
                domain: [*min, *max],
            },
        };
        let r = config.label_rotation;
        Axis {
            config,
            title: title.to_string(),
            scale,
            title_color: theme.get(&format!("{prefix}AxisTitleColor")),
            label_color: theme.get(&format!("{prefix}AxisLabelColor")),
            tick_color: theme.get(&format!("{prefix}AxisTickColor")),
            line_color: theme.get(&format!("{prefix}AxisLineColor")),
            rect: Rect::default(),
            position: AxisPosition::Left,
            range: [0.0, 10.0],
            show_title: false,
            show_label: false,
            show_tick: false,
            show_axis_line: false,
            outer_padding: 0.0,
            title_text_height: 0.0,
            rotation: if (-90.0..=90.0).contains(&r) {
                (r * PI) / 180.0
            } else {
                0.0
            },
        }
    }

    fn set_range(&mut self, range: [f64; 2]) {
        self.range = range;
        if self.position == AxisPosition::Left {
            self.rect.height = range[1] - range[0];
        } else {
            self.rect.width = range[1] - range[0];
        }
    }

    fn get_range(&self) -> [f64; 2] {
        [
            self.range[0] + self.outer_padding,
            self.range[1] - self.outer_padding,
        ]
    }

    fn set_position(&mut self, position: AxisPosition) {
        self.position = position;
        self.set_range(self.range);
    }

    /// The linear scale's domain as `recalculateScale` sets it: reversed on
    /// a left axis, since SVG's y grows downwards.
    fn linear_domain(&self, domain: [f64; 2]) -> [f64; 2] {
        if self.position == AxisPosition::Left {
            [domain[1], domain[0]]
        } else {
            domain
        }
    }

    fn tick_values(&self) -> Vec<Tick> {
        match &self.scale {
            Scale::Band { categories, .. } => categories
                .iter()
                .map(|c| Tick::Category(c.clone()))
                .collect(),
            Scale::Linear { domain } => {
                let [a, b] = self.linear_domain(*domain);
                ticks(a, b, 10.0).into_iter().map(Tick::Number).collect()
            }
        }
    }

    fn scale_category(&self, value: &str) -> f64 {
        match &self.scale {
            Scale::Band { unique, .. } => {
                let [r0, r1] = self.get_range();
                match unique.iter().position(|c| c == value) {
                    Some(i) => band_position(unique.len(), r0, r1, i),
                    None => r0,
                }
            }
            Scale::Linear { .. } => self.scale_number(value.parse().unwrap_or(f64::NAN)),
        }
    }

    fn scale_number(&self, value: f64) -> f64 {
        match &self.scale {
            Scale::Band { .. } => self.scale_category(&js_num(value)),
            Scale::Linear { domain } => {
                let [d0, d1] = self.linear_domain(*domain);
                let [r0, r1] = self.get_range();
                linear(d0, d1, r0, r1, value)
            }
        }
    }

    fn scale_tick(&self, tick: &Tick) -> f64 {
        match tick {
            Tick::Category(c) => self.scale_category(c),
            Tick::Number(n) => self.scale_number(*n),
        }
    }

    fn scale_position(&self, p: &Position) -> f64 {
        match p {
            Position::Category(c) => self.scale_category(c),
            Position::Number(n) => match &self.scale {
                Scale::Band { .. } => self.scale_category(&js_num(*n)),
                Scale::Linear { .. } => self.scale_number(*n),
            },
        }
    }

    fn tick_distance(&self) -> f64 {
        let range = self.get_range();
        (range[0] - range[1]).abs() / self.tick_values().len() as f64
    }

    fn label_dimension(&self) -> (f64, f64) {
        let labels: Vec<String> = self.tick_values().iter().map(Tick::to_text).collect();
        max_dimension(
            &labels,
            self.config.label_font_size,
            self.config.screen_scale,
        )
    }

    fn recalculate_outer_padding_to_draw_bar(&mut self) {
        let distance = self.tick_distance();
        if 0.7 * distance > self.outer_padding * 2.0 {
            self.outer_padding = ((0.7 * distance) / 2.0).floor();
        }
    }

    fn calculate_space_horizontally(&mut self, width: f64, height: f64) {
        let c = self.config;
        let mut available = height;
        if c.show_axis_line && available > c.axis_line_width {
            available -= c.axis_line_width;
            self.show_axis_line = true;
        }
        if c.show_label {
            let (w, h) = self.label_dimension();
            let max_padding = 0.2 * width;
            self.outer_padding = (w / 2.0).min(max_padding);
            let mut required = h;
            if self.position == AxisPosition::Bottom && self.rotation != 0.0 {
                required = required.max(
                    (self.rotation.browser_sin() * w).abs()
                        + (self.rotation.browser_cos() * h).abs(),
                );
            }
            required += c.label_padding * 2.0;
            if required <= available {
                available -= required;
                self.show_label = true;
            }
        }
        if c.show_tick && available >= c.tick_length {
            self.show_tick = true;
            available -= c.tick_length;
        }
        if c.show_title && !self.title.is_empty() {
            let (_, h) = max_dimension(&[&self.title], c.title_font_size, c.screen_scale);
            let required = h + c.title_padding * 2.0;
            self.title_text_height = h;
            if required <= available {
                available -= required;
                self.show_title = true;
            }
        }
        self.rect.width = width;
        self.rect.height = height - available;
    }

    fn calculate_space_vertically(&mut self, width: f64, height: f64) {
        let c = self.config;
        let mut available = width;
        if c.show_axis_line && available > c.axis_line_width {
            available -= c.axis_line_width;
            self.show_axis_line = true;
        }
        if c.show_label {
            let (w, h) = self.label_dimension();
            let max_padding = 0.2 * height;
            self.outer_padding = (h / 2.0).min(max_padding);
            let required = w + c.label_padding * 2.0;
            if required <= available {
                available -= required;
                self.show_label = true;
            }
        }
        if c.show_tick && available >= c.tick_length {
            self.show_tick = true;
            available -= c.tick_length;
        }
        if c.show_title && !self.title.is_empty() {
            let (_, h) = max_dimension(&[&self.title], c.title_font_size, c.screen_scale);
            let required = h + c.title_padding * 2.0;
            self.title_text_height = h;
            if required <= available {
                available -= required;
                self.show_title = true;
            }
        }
        self.rect.width = width - available;
        self.rect.height = height;
    }

    fn calculate_space(&mut self, width: f64, height: f64) -> (f64, f64) {
        if self.position == AxisPosition::Left {
            self.calculate_space_vertically(width, height);
        } else {
            self.calculate_space_horizontally(width, height);
        }
        (self.rect.width, self.rect.height)
    }

    fn set_xy(&mut self, x: f64, y: f64) {
        self.rect.x = x;
        self.rect.y = y;
    }

    fn offset_by_rotation(&self, height: bool) -> f64 {
        if self.rotation == 0.0 {
            return 0.0;
        }
        let (w, h) = self.label_dimension();
        (self.rotation.browser_sin() * if height { h } else { w }) / 2.0
    }

    fn line(&self, path: String) -> PathElem {
        PathElem {
            path,
            fill: None,
            stroke_width: self.config.axis_line_width,
            stroke_fill: self.line_color.clone(),
        }
    }

    fn tick(&self, path: String) -> PathElem {
        PathElem {
            path,
            fill: None,
            stroke_width: self.config.tick_width,
            stroke_fill: self.tick_color.clone(),
        }
    }

    fn label(
        &self,
        text: String,
        x: f64,
        y: f64,
        rotation: f64,
        top: bool,
        h: &'static str,
    ) -> TextElem {
        TextElem {
            x,
            y,
            text,
            fill: self.label_color.clone(),
            vertical_top: top,
            horizontal: h,
            font_size: self.config.label_font_size,
            rotation,
        }
    }

    fn title_elem(&self, x: f64, y: f64, rotation: f64) -> TextElem {
        TextElem {
            x,
            y,
            text: self.title.clone(),
            fill: self.title_color.clone(),
            vertical_top: true,
            horizontal: "center",
            font_size: self.config.title_font_size,
            rotation,
        }
    }

    fn drawables(&self) -> Vec<Drawable> {
        let c = self.config;
        let r = self.rect;
        let line_w = if self.show_axis_line {
            c.axis_line_width
        } else {
            0.0
        };
        let tick_l = if self.show_tick { c.tick_length } else { 0.0 };
        let ticks = self.tick_values();
        let mut out = Vec::new();
        match self.position {
            AxisPosition::Left => {
                if self.show_axis_line {
                    let x = r.x + r.width - c.axis_line_width / 2.0;
                    let path = format!(
                        "M {},{} L {},{}",
                        js_num(x),
                        js_num(r.y),
                        js_num(x),
                        js_num(r.y + r.height)
                    );
                    out.push(drawable(
                        &["left-axis", "axisl-line"],
                        Shape::Path(vec![self.line(path)]),
                    ));
                }
                if self.show_label {
                    let x = r.x + r.width
                        - if self.show_label {
                            c.label_padding
                        } else {
                            0.0
                        }
                        - tick_l
                        - line_w;
                    let data = ticks
                        .iter()
                        .map(|t| {
                            self.label(t.to_text(), x, self.scale_tick(t), 0.0, false, "right")
                        })
                        .collect();
                    out.push(drawable(&["left-axis", "label"], Shape::Text(data)));
                }
                if self.show_tick {
                    let x = r.x + r.width - line_w;
                    let data = ticks
                        .iter()
                        .map(|t| {
                            let y = js_num(self.scale_tick(t));
                            self.tick(format!(
                                "M {},{y} L {},{y}",
                                js_num(x),
                                js_num(x - c.tick_length)
                            ))
                        })
                        .collect();
                    out.push(drawable(&["left-axis", "ticks"], Shape::Path(data)));
                }
                if self.show_title {
                    let t = self.title_elem(r.x + c.title_padding, r.y + r.height / 2.0, 270.0);
                    out.push(drawable(&["left-axis", "title"], Shape::Text(vec![t])));
                }
            }
            AxisPosition::Bottom => {
                if self.show_axis_line {
                    let y = r.y + c.axis_line_width / 2.0;
                    let path = format!(
                        "M {},{} L {},{}",
                        js_num(r.x),
                        js_num(y),
                        js_num(r.x + r.width),
                        js_num(y)
                    );
                    out.push(drawable(
                        &["bottom-axis", "axis-line"],
                        Shape::Path(vec![self.line(path)]),
                    ));
                }
                if self.show_label {
                    let dx = self.offset_by_rotation(true);
                    let y = r.y
                        + c.label_padding
                        + tick_l
                        + line_w
                        + self.offset_by_rotation(false).abs();
                    let rotation = (self.rotation * 180.0) / PI;
                    let data = ticks
                        .iter()
                        .map(|t| {
                            self.label(
                                t.to_text(),
                                self.scale_tick(t) + dx,
                                y,
                                rotation,
                                true,
                                "center",
                            )
                        })
                        .collect();
                    out.push(drawable(&["bottom-axis", "label"], Shape::Text(data)));
                }
                if self.show_tick {
                    let y = r.y + line_w;
                    let data = ticks
                        .iter()
                        .map(|t| {
                            let x = js_num(self.scale_tick(t));
                            self.tick(format!(
                                "M {x},{} L {x},{}",
                                js_num(y),
                                js_num(y + c.tick_length)
                            ))
                        })
                        .collect();
                    out.push(drawable(&["bottom-axis", "ticks"], Shape::Path(data)));
                }
                if self.show_title {
                    let t = self.title_elem(
                        self.range[0] + (self.range[1] - self.range[0]) / 2.0,
                        r.y + r.height - c.title_padding - self.title_text_height,
                        0.0,
                    );
                    out.push(drawable(&["bottom-axis", "title"], Shape::Text(vec![t])));
                }
            }
            AxisPosition::Top => {
                if self.show_axis_line {
                    let y = r.y + r.height - c.axis_line_width / 2.0;
                    let path = format!(
                        "M {},{} L {},{}",
                        js_num(r.x),
                        js_num(y),
                        js_num(r.x + r.width),
                        js_num(y)
                    );
                    out.push(drawable(
                        &["top-axis", "axis-line"],
                        Shape::Path(vec![self.line(path)]),
                    ));
                }
                if self.show_label {
                    let y =
                        r.y + if self.show_title {
                            self.title_text_height + c.title_padding * 2.0
                        } else {
                            0.0
                        } + c.label_padding;
                    let data = ticks
                        .iter()
                        .map(|t| {
                            self.label(t.to_text(), self.scale_tick(t), y, 0.0, true, "center")
                        })
                        .collect();
                    out.push(drawable(&["top-axis", "label"], Shape::Text(data)));
                }
                if self.show_tick {
                    let data = ticks
                        .iter()
                        .map(|t| {
                            let x = js_num(self.scale_tick(t));
                            self.tick(format!(
                                "M {x},{} L {x},{}",
                                js_num(r.y + r.height - line_w),
                                js_num(r.y + r.height - c.tick_length - line_w)
                            ))
                        })
                        .collect();
                    out.push(drawable(&["top-axis", "ticks"], Shape::Path(data)));
                }
                if self.show_title {
                    let t = self.title_elem(r.x + r.width / 2.0, r.y + c.title_padding, 0.0);
                    out.push(drawable(&["top-axis", "title"], Shape::Text(vec![t])));
                }
            }
        }
        out
    }
}

enum Tick {
    Category(String),
    Number(f64),
}

impl Tick {
    fn to_text(&self) -> String {
        match self {
            Tick::Category(c) => c.clone(),
            Tick::Number(n) => js_num(*n),
        }
    }
}

/// d3's `scaleBand` with `paddingInner(1)`, `paddingOuter(0)` and
/// `align(0.5)`: the position of the `i`-th of `n` bands over `[r0, r1]`.
fn band_position(n: usize, r0: f64, r1: f64, i: usize) -> f64 {
    let reverse = r1 < r0;
    let (mut start, stop) = if reverse { (r1, r0) } else { (r0, r1) };
    let n_f = n as f64;
    let step = (stop - start) / (n_f - 1.0).max(1.0);
    start += (stop - start - step * (n_f - 1.0)) * 0.5;
    let i = if reverse { n - 1 - i } else { i };
    start + step * i as f64
}

/// d3's `scaleLinear` from `[d0, d1]` to `[r0, r1]` (`bimap`).
fn linear(d0: f64, d1: f64, r0: f64, r1: f64, x: f64) -> f64 {
    let normalize = |a: f64, b: f64, x: f64| {
        let b = b - a;
        if b != 0.0 {
            (x - a) / b
        } else if b.is_nan() {
            f64::NAN
        } else {
            0.5
        }
    };
    let interpolate = |a: f64, b: f64, t: f64| a * (1.0 - t) + b * t;
    if x.is_nan() {
        return f64::NAN;
    }
    if d1 < d0 {
        interpolate(r1, r0, normalize(d1, d0, x))
    } else {
        interpolate(r0, r1, normalize(d0, d1, x))
    }
}

/// d3-array's `tickSpec`.
fn tick_spec(start: f64, stop: f64, count: f64) -> (f64, f64, f64) {
    let step = (stop - start) / count.max(0.0);
    let power = step.log10().floor();
    let error = step / 10f64.powf(power);
    let factor = if error >= 50f64.sqrt() {
        10.0
    } else if error >= 10f64.sqrt() {
        5.0
    } else if error >= 2f64.sqrt() {
        2.0
    } else {
        1.0
    };
    let (mut i1, mut i2, inc);
    if power < 0.0 {
        let k = 10f64.powf(-power) / factor;
        i1 = js_round(start * k);
        i2 = js_round(stop * k);
        if i1 / k < start {
            i1 += 1.0;
        }
        if i2 / k > stop {
            i2 -= 1.0;
        }
        inc = -k;
    } else {
        let k = 10f64.powf(power) * factor;
        i1 = js_round(start / k);
        i2 = js_round(stop / k);
        if i1 * k < start {
            i1 += 1.0;
        }
        if i2 * k > stop {
            i2 -= 1.0;
        }
        inc = k;
    }
    if i2 < i1 && (0.5..2.0).contains(&count) {
        return tick_spec(start, stop, count * 2.0);
    }
    (i1, i2, inc)
}

/// d3-array's `ticks(start, stop, count)`.
fn ticks(start: f64, stop: f64, count: f64) -> Vec<f64> {
    if count.is_nan() || count <= 0.0 {
        return Vec::new();
    }
    if start == stop {
        return vec![start];
    }
    let reverse = stop < start;
    let (i1, i2, inc) = if reverse {
        tick_spec(stop, start, count)
    } else {
        tick_spec(start, stop, count)
    };
    if i2.is_nan() || i1.is_nan() || i2 < i1 {
        return Vec::new();
    }
    let n = (i2 - i1 + 1.0) as usize;
    (0..n)
        .map(|i| {
            let i = i as f64;
            let k = if reverse { i2 - i } else { i1 + i };
            if inc < 0.0 {
                k / -inc
            } else {
                k * inc
            }
        })
        .collect()
}

/// JavaScript's `Math.round`.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// d3-path's coordinates, rounded to 3 decimals.
fn path_num(x: f64) -> String {
    js_num(js_round(x * 1000.0) / 1000.0)
}

/// Renders a parsed XY chart as a standalone SVG, as Mermaid 12.3.
pub fn render(chart: &XYChart, options: &RenderOptions) -> String {
    let config = Config::new(chart);
    let theme = Theme::resolve(&chart.config, "xyChart");
    let theme_config = ThemeConfig::new(&theme);
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: chart.config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    // XY charts register no styles of their own.
    let css = stylesheet(&style_options, "", &user_styles(&chart.config));

    let mut dom = doc::root(id);
    let main = dom.append(Dom::ROOT, "g");
    dom.attr(main, "class", "main");
    let background = dom.append(main, "rect");
    dom.num(background, "width", config.width)
        .num(background, "height", config.height)
        .attr(background, "class", "background");
    doc::configure_size(&mut dom, js_num(config.height), js_num(config.width), true);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("0 0 {} {}", js_num(config.width), js_num(config.height)),
    );
    dom.attr(background, "fill", theme_config.get("backgroundColor"));
    let tmp = dom.append(Dom::ROOT, "g");
    dom.attr(tmp, "class", "mermaid-tmp-group");

    if !chart.plots.is_empty() {
        let shapes = build(chart, &config, &theme_config);
        draw(&mut dom, main, &shapes, chart, &config, &theme_config);
    }

    doc::finish(
        dom,
        id,
        "xychart",
        Some(chart.acc_title.as_str()),
        Some(chart.acc_descr.as_str()),
        css,
    )
}

/// The plot colors (`plotColorPalette`, comma-separated).
fn palette(theme: &ThemeConfig) -> Vec<String> {
    theme
        .get("plotColorPalette")
        .split(',')
        .map(|c| c.trim().to_string())
        .collect()
}

/// Mermaid's `Orchestrator`: lays the components out and lists their shapes.
fn build(chart: &XYChart, config: &Config, theme: &ThemeConfig) -> Vec<Drawable> {
    let colors = palette(theme);
    let color = |i: usize| colors[if i == 0 { 0 } else { i % colors.len() }].clone();
    let title = chart.title.clone();
    let mut x_axis = Axis::new(
        &chart.x_axis.domain,
        &chart.x_axis.title,
        &config.x_axis,
        theme,
        "x",
    );
    let mut y_axis = Axis::new(
        &chart.y_axis.domain,
        &chart.y_axis.title,
        &config.y_axis,
        theme,
        "y",
    );

    let mut available_width = config.width;
    let mut available_height = config.height;
    let mut chart_width = (available_width * config.plot_reserved_space_percent / 100.0).floor();
    let mut chart_height = (available_height * config.plot_reserved_space_percent / 100.0).floor();
    available_width -= chart_width;
    available_height -= chart_height;

    // Title.
    let (title_w, title_h) = max_dimension(&[&title], config.title_font_size, config.screen_scale);
    let mut title_rect = Rect::default();
    let mut title_width = 0.0;
    let mut show_title = false;
    let title_height_required = title_h + 2.0 * config.title_padding;
    if title_height_required <= available_height && config.show_title && !title.is_empty() {
        title_rect.width = title_w.max(config.width);
        title_rect.height = title_height_required;
        title_width = title_w;
        show_title = true;
    }
    let title_space = title_rect.height;
    available_height -= title_space;

    // Legend (its space is computed after the axes').
    let legend_plots: Vec<usize> = if config.show_legend {
        (0..chart.plots.len())
            .filter(|&i| !chart.plots[i].title.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    let font = config.legend_font_size;
    let marker_size = font * 0.75;
    let marker_spacing = font * 0.35;
    let item_spacing = font * 0.5;
    let mut legend_visible: Vec<usize> = Vec::new();
    let mut legend_space_fn = |width: f64, height: f64| {
        if legend_plots.is_empty() {
            return (0.0, 0.0);
        }
        let titles: Vec<&str> = legend_plots
            .iter()
            .map(|&i| chart.plots[i].title.as_str())
            .collect();
        let (text_w, _) = max_dimension(&titles, font, config.screen_scale);
        let n = legend_plots.len() as f64;
        let w = config.legend_padding * 2.0 + marker_size + marker_spacing + text_w;
        let h = config.legend_padding * 2.0 + n * font + (n - 1.0) * item_spacing;
        if w <= width && h <= height {
            legend_visible = legend_plots.clone();
            (w, h)
        } else {
            (0.0, 0.0)
        }
    };

    let (plot_x, plot_y, title_y_end);
    if config.horizontal {
        title_y_end = title_space;
        x_axis.set_position(AxisPosition::Left);
        let (w, _) = x_axis.calculate_space(available_width, available_height);
        available_width -= w;
        plot_x = w;
        y_axis.set_position(AxisPosition::Top);
        let (_, h) = y_axis.calculate_space(available_width, available_height);
        available_height -= h;
        plot_y = title_y_end + h;
    } else {
        title_y_end = 0.0;
        plot_y = title_space;
        x_axis.set_position(AxisPosition::Bottom);
        let (_, h) = x_axis.calculate_space(available_width, available_height);
        available_height -= h;
        y_axis.set_position(AxisPosition::Left);
        let (w, _) = y_axis.calculate_space(available_width, available_height);
        plot_x = w;
        available_width -= w;
    }
    let legend_space = legend_space_fn(available_width, chart_height);
    available_width -= legend_space.0;
    if available_width > 0.0 {
        chart_width += available_width;
    }
    if available_height > 0.0 {
        chart_height += available_height;
    }
    let plot_rect = Rect {
        x: plot_x,
        y: plot_y,
        width: chart_width,
        height: chart_height,
    };

    // `ChartTitle.alignTo(plotX, plotX + chartWidth)`.
    let half = title_width.min(config.width) / 2.0;
    let center = ((plot_x + plot_x + chart_width) / 2.0)
        .max(half)
        .min(config.width - half);
    title_rect.x = center - half;
    title_rect.width = half * 2.0;
    let legend_x = plot_x + chart_width;
    let legend_y = plot_y + ((chart_height - legend_space.1) / 2.0).max(0.0);

    if config.horizontal {
        y_axis.set_range([plot_x, plot_x + chart_width]);
        y_axis.set_xy(plot_x, title_y_end);
        x_axis.set_range([plot_y, plot_y + chart_height]);
        x_axis.set_xy(0.0, plot_y);
    } else {
        x_axis.set_range([plot_x, plot_x + chart_width]);
        x_axis.set_xy(plot_x, plot_y + chart_height);
        y_axis.set_range([plot_y, plot_y + chart_height]);
        y_axis.set_xy(0.0, plot_y);
    }
    if chart.plots.iter().any(|p| p.kind == PlotKind::Bar) {
        x_axis.recalculate_outer_padding_to_draw_bar();
    }

    let mut out = Vec::new();
    // Title.
    if show_title {
        out.push(drawable(
            &["chart-title"],
            Shape::Text(vec![TextElem {
                font_size: config.title_font_size,
                text: chart.title.clone(),
                vertical_top: false,
                horizontal: "center",
                x: title_rect.x + title_rect.width / 2.0,
                y: title_rect.y + title_rect.height / 2.0,
                fill: theme.get("titleColor"),
                rotation: 0.0,
            }]),
        ));
    }
    // Plots.
    for (i, plot) in chart.plots.iter().enumerate() {
        let data: Vec<(f64, f64)> = plot
            .points
            .iter()
            .map(|p| (x_axis.scale_position(&p.x), y_axis.scale_number(p.y)))
            .collect();
        match plot.kind {
            PlotKind::Line => {
                let stroke = color(i);
                let mut path = String::new();
                for (j, &(px, py)) in data.iter().enumerate() {
                    let (x, y) = if config.horizontal {
                        (py, px)
                    } else {
                        (px, py)
                    };
                    path.push(if j == 0 { 'M' } else { 'L' });
                    path.push_str(&path_num(x));
                    path.push(',');
                    path.push_str(&path_num(y));
                }
                if data.len() == 1 {
                    path.push('Z');
                }
                if path.is_empty() {
                    continue;
                }
                let group = format!("line-plot-{i}");
                out.push(drawable(
                    &["plot", &group],
                    Shape::Path(vec![PathElem {
                        path,
                        fill: None,
                        stroke_width: 2.0,
                        stroke_fill: stroke.clone(),
                    }]),
                ));
                if plot.points.iter().any(|p| !p.label.is_empty()) {
                    let mut texts = Vec::new();
                    for (point, &(px, py)) in plot.points.iter().zip(&data) {
                        if point.label.is_empty() {
                            continue;
                        }
                        texts.push(if config.horizontal {
                            TextElem {
                                x: py + 10.0,
                                y: px,
                                text: point.label.clone(),
                                fill: stroke.clone(),
                                vertical_top: false,
                                horizontal: "left",
                                font_size: 12.0,
                                rotation: 0.0,
                            }
                        } else {
                            TextElem {
                                x: px,
                                y: py - 10.0,
                                text: point.label.clone(),
                                fill: stroke.clone(),
                                vertical_top: false,
                                horizontal: "center",
                                font_size: 12.0,
                                rotation: 0.0,
                            }
                        });
                    }
                    if !texts.is_empty() {
                        out.push(drawable(&["plot", &group, "labels"], Shape::Text(texts)));
                    }
                }
            }
            PlotKind::Bar => {
                let fill = color(i);
                let bar_width =
                    (x_axis.outer_padding * 2.0).min(x_axis.tick_distance()) * (1.0 - 0.05);
                let half_width = bar_width / 2.0;
                let rects = data
                    .iter()
                    .map(|&(px, py)| {
                        if config.horizontal {
                            RectElem {
                                x: plot_rect.x,
                                y: px - half_width,
                                height: bar_width,
                                width: py - plot_rect.x,
                                fill: fill.clone(),
                                stroke_width: 0.0,
                                stroke_fill: fill.clone(),
                            }
                        } else {
                            RectElem {
                                x: px - half_width,
                                y: py,
                                width: bar_width,
                                height: plot_rect.y + plot_rect.height - py,
                                fill: fill.clone(),
                                stroke_width: 0.0,
                                stroke_fill: fill.clone(),
                            }
                        }
                    })
                    .collect();
                out.push(drawable(
                    &["plot", &format!("bar-plot-{i}")],
                    Shape::Rect(rects),
                ));
            }
        }
    }
    // Legend.
    if !legend_visible.is_empty() {
        let row = font + item_spacing;
        let start_x = legend_x + config.legend_padding;
        let start_y = legend_y + config.legend_padding;
        let mut bars = Vec::new();
        let mut lines = Vec::new();
        for (index, &i) in legend_visible.iter().enumerate() {
            let index = index as f64;
            if chart.plots[i].kind == PlotKind::Bar {
                bars.push(RectElem {
                    x: start_x,
                    y: start_y + index * row,
                    width: marker_size,
                    height: marker_size,
                    fill: color(i),
                    stroke_fill: color(i),
                    stroke_width: 0.0,
                });
            } else {
                let y = js_num(start_y + index * row + marker_size / 2.0);
                lines.push(PathElem {
                    path: format!(
                        "M {},{y} L {},{y}",
                        js_num(start_x),
                        js_num(start_x + marker_size)
                    ),
                    fill: None,
                    stroke_fill: color(i),
                    stroke_width: 2.0,
                });
            }
        }
        out.push(drawable(&["legend", "markers"], Shape::Rect(bars)));
        out.push(drawable(&["legend", "markers"], Shape::Path(lines)));
        let labels = legend_visible
            .iter()
            .enumerate()
            .map(|(index, &i)| TextElem {
                text: chart.plots[i].title.clone(),
                x: start_x + marker_size + marker_spacing,
                y: start_y + index as f64 * row + marker_size / 2.0,
                fill: theme.get("legendTextColor"),
                font_size: font,
                rotation: 0.0,
                vertical_top: false,
                horizontal: "left",
            })
            .collect();
        out.push(drawable(&["legend", "label"], Shape::Text(labels)));
    }
    out.extend(x_axis.drawables());
    out.extend(y_axis.drawables());
    out
}

/// Mermaid's `draw`: appends each shape to its nested group.
fn draw(
    dom: &mut Dom,
    main: NodeId,
    shapes: &[Drawable],
    chart: &XYChart,
    config: &Config,
    theme: &ThemeConfig,
) {
    let mut groups: Vec<(String, NodeId)> = Vec::new();
    let label_data: Vec<String> = chart.plots[0].points.iter().map(|p| js_num(p.y)).collect();
    for shape in shapes {
        let empty = match &shape.shape {
            Shape::Rect(d) => d.is_empty(),
            Shape::Text(d) => d.is_empty(),
            Shape::Path(d) => d.is_empty(),
        };
        if empty {
            continue;
        }
        // `getGroup`.
        let mut elem = main;
        let mut prefix = String::new();
        for (i, name) in shape.groups.iter().enumerate() {
            let mut parent = main;
            if i > 0 {
                if let Some(&(_, g)) = groups.iter().find(|(k, _)| *k == prefix) {
                    parent = g;
                }
            }
            prefix.push_str(name);
            elem = match groups.iter().find(|(k, _)| *k == prefix) {
                Some(&(_, g)) => g,
                None => {
                    let g = dom.append(parent, "g");
                    dom.attr(g, "class", name.clone());
                    groups.push((prefix.clone(), g));
                    g
                }
            };
        }
        match &shape.shape {
            Shape::Rect(data) => {
                for d in data {
                    let r = dom.append(elem, "rect");
                    dom.num(r, "x", d.x)
                        .num(r, "y", d.y)
                        .num(r, "width", d.width)
                        .num(r, "height", d.height)
                        .attr(r, "fill", d.fill.clone())
                        .attr(r, "stroke", d.stroke_fill.clone())
                        .num(r, "stroke-width", d.stroke_width);
                }
                if config.show_data_label {
                    data_labels(dom, elem, data, &label_data, config, theme);
                }
            }
            Shape::Text(data) => {
                for d in data {
                    let t = dom.append(elem, "text");
                    dom.attr(t, "x", "0")
                        .attr(t, "y", "0")
                        .attr(t, "fill", d.fill.clone())
                        .num(t, "font-size", d.font_size)
                        .attr(
                            t,
                            "dominant-baseline",
                            if d.vertical_top {
                                "text-before-edge"
                            } else {
                                "middle"
                            },
                        )
                        .attr(
                            t,
                            "text-anchor",
                            match d.horizontal {
                                "left" => "start",
                                "right" => "end",
                                _ => "middle",
                            },
                        )
                        .attr(
                            t,
                            "transform",
                            format!(
                                "translate({}, {}) rotate({})",
                                js_num(d.x),
                                js_num(d.y),
                                js_num(d.rotation)
                            ),
                        )
                        .text(t, decode_entity_markers(&d.text).to_string());
                }
            }
            Shape::Path(data) => {
                for d in data {
                    let p = dom.append(elem, "path");
                    dom.attr(p, "d", d.path.clone())
                        .attr(p, "fill", d.fill.clone().unwrap_or_else(|| "none".into()))
                        .attr(p, "stroke", d.stroke_fill.clone())
                        .num(p, "stroke-width", d.stroke_width);
                }
            }
        }
    }
}

/// The value labels Mermaid writes over bars when `showDataLabel` is set
/// (on every rect shape, legend markers included, with the first plot's
/// values).
fn data_labels(
    dom: &mut Dom,
    group: NodeId,
    data: &[RectElem],
    label_data: &[String],
    config: &Config,
    theme: &ThemeConfig,
) {
    let outside = config.show_data_label_outside_bar;
    let items: Vec<(&RectElem, &str)> = data
        .iter()
        .enumerate()
        .filter_map(|(i, d)| Some((d, label_data.get(i)?.as_str())))
        .filter(|(d, _)| d.width > 0.0 && d.height > 0.0)
        .collect();
    let len = |s: &str| s.encode_utf16().count() as f64;
    let color = theme.get("dataLabelColor");
    if config.horizontal {
        let fits = |d: &RectElem, label: &str, size: f64| size * len(label) * 0.7 <= d.width - 10.0;
        let size = items
            .iter()
            .map(|&(d, label)| {
                let mut size = d.height * 0.7;
                while !fits(d, label, size) && size > 0.0 {
                    size -= 1.0;
                }
                size
            })
            .fold(f64::INFINITY, f64::min)
            .floor();
        for (d, label) in items {
            let t = dom.append(group, "text");
            dom.num(
                t,
                "x",
                if outside {
                    d.x + d.width + 10.0
                } else {
                    d.x + d.width - 10.0
                },
            )
            .num(t, "y", d.y + d.height / 2.0)
            .attr(t, "text-anchor", if outside { "start" } else { "end" })
            .attr(t, "dominant-baseline", "middle")
            .attr(t, "fill", color.clone())
            .attr(t, "font-size", format!("{}px", js_num(size)))
            .text(t, label.to_string());
        }
    } else {
        let fits = |d: &RectElem, label: &str, size: f64| {
            let text_width = size * len(label) * 0.7;
            let center = d.x + d.width / 2.0;
            let left = center - text_width / 2.0;
            let right = center + text_width / 2.0;
            left >= d.x && right <= d.x + d.width && d.y + 10.0 + size <= d.y + d.height
        };
        let size = items
            .iter()
            .map(|&(d, label)| {
                let mut size = d.width / (len(label) * 0.7);
                while !fits(d, label, size) && size > 0.0 {
                    size -= 1.0;
                }
                size
            })
            .fold(f64::INFINITY, f64::min)
            .floor();
        for (d, label) in items {
            let t = dom.append(group, "text");
            dom.num(t, "x", d.x + d.width / 2.0)
                .num(t, "y", if outside { d.y - 10.0 } else { d.y + 10.0 })
                .attr(t, "text-anchor", "middle")
                .attr(
                    t,
                    "dominant-baseline",
                    if outside { "auto" } else { "hanging" },
                )
                .attr(t, "fill", color.clone())
                .attr(t, "font-size", format!("{}px", js_num(size)))
                .text(t, label.to_string());
        }
    }
}
