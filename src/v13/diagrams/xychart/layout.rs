//! The XY chart layout. Ports `src/config.ts` and `src/layout/{layout,axis,legend,text,scale,
//! walk,metrics}.ts` of `@mermaid-js/diagram-xychart`: v12's chart builder without d3, every
//! text measured first, then space handed out in v12's order.

use std::collections::HashMap;

use super::clear::{
    default_point_label, line_obstacles, place_bar_data_label, resolve_point_labels, BarLabelInput,
    CollisionIndex, Grid, LineObstacle, Pending,
};
use super::{XData, XyChartModel};
use crate::jsmath;
use crate::v13::core::config::value::Value;
use crate::v13::core::config::{ConfigExt, Map};
use crate::v13::core::svg::escape::{js_number, js_round};
use crate::v13::core::text::{
    label_source, layout_label, FontKey, InlineSpans, LabelOptions, Markup, MeasuredLabel, Measurer,
};
use crate::v13::diagrams::chart_kit::{config_range, js_max, js_min, js_number_of};
use crate::v13::shared::layout::{Rect, RectUnion};

pub(crate) const NORMAL_WEIGHT: f64 = 400.0;

// `XYCHART_METRICS`.
const BAR_PADDING: f64 = 0.05;
const MAX_OUTER_PADDING: f64 = 0.2;
const BAR_TO_TICK: f64 = 0.7;
const LEGEND_MARKER: f64 = 0.75;
const LEGEND_ITEM_SPACING: f64 = 0.5;
const LEGEND_MARKER_SPACING: f64 = 0.35;
const POINT_LABEL_FONT_SIZE: f64 = 12.0;
const DATA_LABEL_CHAR_WIDTH: f64 = 0.7;
const DATA_LABEL_MARGIN: f64 = 10.0;
const DATA_LABEL_START: f64 = 0.7;
const DATA_LABEL_STEP: f64 = 1.0;
const DATA_LABEL_MIN_SIZE: f64 = 8.0;
const TICK_COUNT: f64 = 10.0;
const INITIAL_AXIS_LENGTH: f64 = 10.0;
const VALUE_LIMIT: f64 = 1e300;

/// One axis's options (`XyChartAxisOptions`).
#[derive(Debug, Clone)]
pub(crate) struct AxisOptions {
    pub show_label: bool,
    pub label_font_size: f64,
    pub label_padding: f64,
    pub show_title: bool,
    pub title_font_size: f64,
    pub title_padding: f64,
    pub show_tick: bool,
    pub tick_length: f64,
    pub tick_width: f64,
    pub show_axis_line: bool,
    pub axis_line_width: f64,
    pub label_rotation: f64,
}

/// `XyChartOptions`.
#[derive(Debug, Clone)]
pub(crate) struct Options {
    pub use_max_width: bool,
    pub width: f64,
    pub height: f64,
    pub title_font_size: f64,
    pub title_padding: f64,
    pub show_data_label: bool,
    pub show_data_label_outside_bar: bool,
    pub show_title: bool,
    pub show_legend: bool,
    pub legend_font_size: f64,
    pub legend_padding: f64,
    pub horizontal: bool,
    pub plot_reserved_space_percent: f64,
    pub x_axis: AxisOptions,
    pub y_axis: AxisOptions,
}

/// `xyChartOptions`.
pub(crate) fn options_of(config: &Map) -> Options {
    let num = |key: &str, d: f64| {
        config_range(
            config,
            &format!("xyChart.{key}"),
            d,
            f64::NEG_INFINITY,
            f64::INFINITY,
        )
    };
    let flag = |key: &str, d: bool| config.flag(&format!("xyChart.{key}")).unwrap_or(d);
    let axis = |key: &str| {
        let n = |k: &str, d: f64| num(&format!("{key}.{k}"), d);
        let f = |k: &str, d: bool| flag(&format!("{key}.{k}"), d);
        let rotation = n("labelRotation", 0.0);
        AxisOptions {
            show_label: f("showLabel", true),
            label_font_size: n("labelFontSize", 14.0),
            label_padding: n("labelPadding", 5.0),
            show_title: f("showTitle", true),
            title_font_size: n("titleFontSize", 16.0),
            title_padding: n("titlePadding", 5.0),
            show_tick: f("showTick", true),
            tick_length: n("tickLength", 5.0),
            tick_width: n("tickWidth", 2.0),
            show_axis_line: f("showAxisLine", true),
            axis_line_width: n("axisLineWidth", 2.0),
            label_rotation: if (-90.0..=90.0).contains(&rotation) {
                rotation
            } else {
                0.0
            },
        }
    };
    Options {
        use_max_width: flag("useMaxWidth", true),
        width: num("width", 700.0),
        height: num("height", 500.0),
        title_font_size: num("titleFontSize", 20.0),
        title_padding: num("titlePadding", 10.0),
        show_data_label: flag("showDataLabel", false),
        show_data_label_outside_bar: flag("showDataLabelOutsideBar", false),
        show_title: flag("showTitle", true),
        show_legend: flag("showLegend", true),
        legend_font_size: num("legendFontSize", 14.0),
        legend_padding: num("legendPadding", 10.0),
        horizontal: config.str("xyChart.chartOrientation") == Some("horizontal"),
        plot_reserved_space_percent: num("plotReservedSpacePercent", 50.0),
        x_axis: axis("xAxis"),
        y_axis: axis("yAxis"),
    }
}

/// A measured text (`Measured`).
#[derive(Debug, Clone)]
pub(crate) struct Measured {
    pub text: String,
    pub size: f64,
    pub width: f64,
    pub height: f64,
    pub line_height: f64,
    pub baseline: f64,
    pub label: Option<MeasuredLabel>,
}

/// `textMeasure`.
pub(crate) struct Texts<'a> {
    measurer: &'a Measurer,
    inline: &'a InlineSpans,
    family: String,
    always: bool,
    marked: std::collections::HashSet<String>,
}

/// `RE_NUMBER`: `^[-+]?(?:\d+(?:\.\d*)?|\.\d+)$`.
fn is_number_text(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'-' | b'+')));
    let int = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    i += int;
    if int > 0 {
        if i == b.len() {
            return true;
        }
        if b[i] != b'.' {
            return false;
        }
        return b[i + 1..].iter().all(u8::is_ascii_digit);
    }
    b.get(i) == Some(&b'.') && b.len() > i + 1 && b[i + 1..].iter().all(u8::is_ascii_digit)
}

impl<'a> Texts<'a> {
    pub(super) fn new(
        model: &XyChartModel,
        config: &Map,
        measurer: &'a Measurer,
        inline: &'a InlineSpans,
        family: String,
    ) -> Texts<'a> {
        Texts {
            measurer,
            inline,
            family,
            always: matches!(config.at("markdownAlwaysOn"), Some(Value::Bool(true))),
            marked: model.markdown_strings.iter().cloned().collect(),
        }
    }

    pub(crate) fn font(&self, size: f64) -> FontKey {
        FontKey {
            family: self.family.clone(),
            size,
            weight: NORMAL_WEIGHT,
        }
    }

    pub(crate) fn label(&self, text: &str, size: f64) -> Measured {
        let font = self.font(size);
        let (t, markup) = if is_number_text(text) {
            (text.to_string(), Markup::Plain)
        } else {
            let markdown = self.marked.contains(text);
            let inner = if markdown {
                &text[1..text.len() - 1]
            } else {
                text
            };
            let src = label_source(inner, markdown, self.always);
            (src.text, src.markup)
        };
        let label = layout_label(
            &t,
            &font,
            f64::INFINITY,
            self.measurer,
            LabelOptions {
                markup,
                inline: Some(self.inline),
                ..LabelOptions::default()
            },
        );
        Measured {
            text: text.to_string(),
            size,
            width: label.width,
            height: label.height,
            line_height: label.line_height,
            baseline: label.baseline,
            label: Some(label),
        }
    }

    pub(crate) fn plain(&self, text: &str, size: f64) -> Measured {
        let font = self.font(size);
        let m = self.measurer.metrics(&font);
        Measured {
            text: text.to_string(),
            size,
            width: self.measurer.width(text, &font, 0),
            height: m.line_height,
            line_height: m.line_height,
            baseline: m.ascent,
            label: None,
        }
    }

    /// `getMaxDimension`.
    fn max(&self, texts: &[Measured], size: f64) -> (f64, f64) {
        if texts.is_empty() {
            return (0.0, self.measurer.metrics(&self.font(size)).line_height);
        }
        let (mut w, mut h) = (0.0f64, 0.0f64);
        for t in texts {
            w = js_max(w, t.width);
            h = js_max(h, t.height);
        }
        (w, h)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Baseline {
    Top,
    Hanging,
    Middle,
    Alphabetic,
}

/// `XyText`: a placed text.
#[derive(Debug, Clone)]
pub(crate) struct XyText {
    pub x: f64,
    pub y: f64,
    pub anchor: Anchor,
    pub baseline: Baseline,
    pub rotation: f64,
    pub text: String,
    pub size: f64,
    pub bx: Rect,
    pub label: Option<MeasuredLabel>,
    pub outside: Option<bool>,
}

/// `place`.
pub(crate) fn place(
    m: &Measured,
    x: f64,
    y: f64,
    anchor: Anchor,
    baseline: Baseline,
    rotation: f64,
) -> XyText {
    let mut top = y;
    if baseline == Baseline::Middle {
        top -= m.height / 2.0;
    } else if baseline == Baseline::Alphabetic {
        top -= m.baseline;
    }
    let shift = match anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => 0.5,
        Anchor::End => 1.0,
    };
    XyText {
        x,
        y,
        anchor,
        baseline,
        rotation,
        text: m.text.clone(),
        size: m.size,
        bx: Rect::new(x - shift * m.width, top, m.width, m.height),
        label: m.label.clone(),
        outside: None,
    }
}

/// `textBounds`.
fn text_bounds(t: &XyText) -> Rect {
    let b = t.bx;
    if t.rotation == 0.0 {
        return b;
    }
    let a = t.rotation * std::f64::consts::PI / 180.0;
    let (cos, sin) = (jsmath::cos(a), jsmath::sin(a));
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for (cx, cy) in [
        (b.x, b.y),
        (b.x + b.width, b.y),
        (b.x, b.y + b.height),
        (b.x + b.width, b.y + b.height),
    ] {
        let (dx, dy) = (cx - t.x, cy - t.y);
        let x = t.x + dx * cos - dy * sin;
        let y = t.y + dx * sin + dy * cos;
        x0 = js_min(x0, x);
        y0 = js_min(y0, y);
        x1 = js_max(x1, x);
        y1 = js_max(y1, y);
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// A straight stroke.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Segment {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
}

/// `clamp`: `v` held inside `[a, b]`, either way round.
pub(crate) fn clamp(v: f64, a: f64, b: f64) -> f64 {
    js_min(js_max(v, js_min(a, b)), js_max(a, b))
}

/// `spansZero`: whether bars grow from zero.
pub(super) fn spans_zero((a, b): (f64, f64)) -> bool {
    js_min(a, b) < 0.0 && js_max(a, b) >= 0.0
}

pub(super) fn finite_value(v: f64) -> f64 {
    clamp(v, -VALUE_LIMIT, VALUE_LIMIT)
}

// ---- d3 ---------------------------------------------------------------------------------

/// d3-array `tickSpec`.
fn tick_spec(start: f64, stop: f64, count: f64) -> (f64, f64, f64) {
    let step = (stop - start) / js_max(0.0, count);
    let power = step.log10().floor();
    let error = step / jsmath::pow(10.0, power);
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
        let k = jsmath::pow(10.0, -power) / factor;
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
        let k = jsmath::pow(10.0, power) * factor;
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

/// d3-array `ticks`.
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
    let n = i2 - i1 + 1.0;
    // JavaScript throws on an array that long; never allocate one.
    if !(n.is_finite() && n <= 1e6) {
        return Vec::new();
    }
    let n = n as usize;
    (0..n)
        .map(|i| {
            let k = if reverse {
                i2 - i as f64
            } else {
                i1 + i as f64
            };
            if inc < 0.0 {
                k / -inc
            } else {
                k * inc
            }
        })
        .collect()
}

/// d3-shape `line()`'s path through one run (3 decimals).
fn line_path(points: &[Point]) -> String {
    let round = |v: f64| js_round(v * 1000.0) / 1000.0;
    let mut out = String::new();
    for (i, p) in points.iter().enumerate() {
        out.push(if i == 0 { 'M' } else { 'L' });
        out.push_str(&js_number(round(p.x)));
        out.push(',');
        out.push_str(&js_number(round(p.y)));
    }
    if points.len() == 1 {
        out.push('Z');
    }
    out
}

// ---- axis -------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Position {
    Bottom,
    Left,
    Top,
}

/// A tick value: a category or a number.
#[derive(Debug, Clone)]
pub(crate) enum Value2 {
    Str(String),
    Num(f64),
}

/// One drawn tick.
#[derive(Debug, Clone)]
pub(crate) struct Tick {
    pub value: Value2,
    pub line: Option<Segment>,
    pub label: Option<XyText>,
}

/// `XyAxisLayout`, what the renderer reads.
#[derive(Debug, Clone)]
pub(crate) struct AxisLayout {
    pub position: Position,
    pub ast: Option<String>,
    pub ticks: Vec<Tick>,
    pub tick_width: f64,
    pub line: Option<Segment>,
    pub line_width: f64,
    pub title: Option<XyText>,
    /// A band axis's categories, duplicates kept.
    pub categories: Option<Vec<String>>,
    /// A linear axis's domain as the scale reads it: reversed on a left axis.
    pub domain: (f64, f64),
}

pub(super) enum Scale {
    Band(HashMap<String, f64>),
    Linear { d0: f64, d1: f64, r0: f64, r1: f64 },
}

impl Scale {
    /// `bandScale`.
    pub(super) fn band(c: &[String], (r0, r1): (f64, f64)) -> Scale {
        // d3 `scaleBand` with paddingInner 1, paddingOuter 0, align 0.5.
        let mut unique: Vec<&str> = Vec::new();
        let mut seen: HashMap<&str, ()> = HashMap::new();
        for s in c {
            if seen.insert(s.as_str(), ()).is_none() {
                unique.push(s);
            }
        }
        let n = unique.len() as f64;
        let reverse = r1 < r0;
        let mut start = if reverse { r1 } else { r0 };
        let stop = if reverse { r0 } else { r1 };
        let step = (stop - start) / js_max(1.0, n - 1.0);
        start += (stop - start - step * (n - 1.0)) * 0.5;
        let mut values: Vec<f64> = (0..unique.len()).map(|i| start + step * i as f64).collect();
        if reverse {
            values.reverse();
        }
        Scale::Band(
            unique
                .into_iter()
                .zip(values)
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    /// `linearScale`.
    pub(super) fn linear(domain: (f64, f64), range: (f64, f64)) -> Scale {
        let ((mut d0, mut d1), (mut r0, mut r1)) = (domain, range);
        if d1 < d0 {
            std::mem::swap(&mut d0, &mut d1);
            std::mem::swap(&mut r0, &mut r1);
        }
        Scale::Linear { d0, d1, r0, r1 }
    }

    /// Where a linear scale puts a number.
    pub(super) fn number(&self, x: f64) -> f64 {
        match *self {
            Scale::Linear { d0, d1, r0, r1 } => {
                // d3 `normalize`: an empty (or NaN) span maps everything to the middle.
                let span = d1 - d0;
                let k = if span != 0.0 && !span.is_nan() {
                    (x - d0) / span
                } else {
                    0.5
                };
                r0 * (1.0 - k) + r1 * k
            }
            Scale::Band(_) => 0.0,
        }
    }
}

/// v12's `BaseAxis` with `BandAxis` and `LinearAxis`.
struct Axis<'a> {
    categories: Option<&'a [String]>,
    domain: (f64, f64),
    opts: &'a AxisOptions,
    ast: Option<String>,
    position: Position,
    range: (f64, f64),
    bx: Rect,
    show_title: bool,
    show_label: bool,
    show_tick: bool,
    show_line: bool,
    padding: f64,
    title_height: f64,
    rotation: f64,
    values: Vec<Value2>,
    labels: Vec<Measured>,
    label_size: (f64, f64),
    title_text: Option<Measured>,
    scale: Scale,
}

impl<'a> Axis<'a> {
    fn new(
        categories: Option<&'a [String]>,
        domain: (f64, f64),
        title: &str,
        ast: Option<String>,
        opts: &'a AxisOptions,
        texts: &Texts<'_>,
    ) -> Self {
        let values: Vec<Value2> = match categories {
            Some(c) => c.iter().map(|c| Value2::Str(c.clone())).collect(),
            None => ticks(domain.0, domain.1, TICK_COUNT)
                .into_iter()
                .map(Value2::Num)
                .collect(),
        };
        let labels: Vec<Measured> = values
            .iter()
            .map(|v| match v {
                Value2::Str(s) => texts.label(s, opts.label_font_size),
                Value2::Num(n) => texts.plain(&js_number(*n), opts.label_font_size),
            })
            .collect();
        let label_size = texts.max(&labels, opts.label_font_size);
        let title_text = (!title.is_empty()).then(|| texts.label(title, opts.title_font_size));
        let mut a = Axis {
            categories,
            domain,
            opts,
            ast,
            position: Position::Left,
            range: (0.0, INITIAL_AXIS_LENGTH),
            bx: Rect::default(),
            show_title: false,
            show_label: false,
            show_tick: false,
            show_line: false,
            padding: 0.0,
            title_height: 0.0,
            rotation: opts.label_rotation * std::f64::consts::PI / 180.0,
            values,
            labels,
            label_size,
            title_text,
            scale: Scale::Band(HashMap::new()),
        };
        a.rescale();
        a
    }

    fn set_position(&mut self, p: Position) {
        self.position = p;
        self.set_range(self.range);
    }

    fn set_range(&mut self, range: (f64, f64)) {
        self.range = range;
        if self.position == Position::Left {
            self.bx.height = range.1 - range.0;
        } else {
            self.bx.width = range.1 - range.0;
        }
        self.rescale();
    }

    fn set_origin(&mut self, x: f64, y: f64) {
        self.bx.x = x;
        self.bx.y = y;
    }

    fn padded_range(&self) -> (f64, f64) {
        (self.range.0 + self.padding, self.range.1 - self.padding)
    }

    fn tick_distance(&self) -> f64 {
        let (a, b) = self.padded_range();
        (a - b).abs() / js_max(1.0, self.values.len() as f64)
    }

    fn pad_for_bars(&mut self) {
        if BAR_TO_TICK * self.tick_distance() > self.padding * 2.0 {
            self.padding = ((BAR_TO_TICK * self.tick_distance()) / 2.0).floor();
        }
        self.rescale();
    }

    fn rescale(&mut self) {
        let (r0, r1) = self.padded_range();
        self.scale = match self.categories {
            Some(c) => Scale::band(c, (r0, r1)),
            None => Scale::linear(self.scale_domain(), (r0, r1)),
        };
    }

    fn scale_domain(&self) -> (f64, f64) {
        let (a, b) = self.domain;
        if self.position == Position::Left {
            (b, a)
        } else {
            (a, b)
        }
    }

    fn scale_str(&self, v: &str) -> f64 {
        let r0 = self.padded_range().0;
        match &self.scale {
            Scale::Band(m) => m.get(v).copied().unwrap_or(r0),
            Scale::Linear { .. } => {
                let n = js_number_of(v);
                if n.is_finite() {
                    self.scale.number(n)
                } else {
                    r0
                }
            }
        }
    }

    fn scale_num(&self, v: f64) -> f64 {
        match &self.scale {
            Scale::Band(_) => self.scale_str(&js_number(v)),
            Scale::Linear { .. } => {
                if v.is_finite() {
                    self.scale.number(v)
                } else {
                    self.padded_range().0
                }
            }
        }
    }

    fn scale_value(&self, v: &Value2) -> f64 {
        match v {
            Value2::Str(s) => self.scale_str(s),
            Value2::Num(n) => self.scale_num(*n),
        }
    }

    /// `calculateSpace`.
    fn calculate_space(&mut self, avail_w: f64, avail_h: f64) -> (f64, f64) {
        let o = self.opts;
        let left = self.position == Position::Left;
        let (across, along) = if left {
            (avail_w, avail_h)
        } else {
            (avail_h, avail_w)
        };
        let mut room = across;
        if o.show_axis_line && room > o.axis_line_width {
            room -= o.axis_line_width;
            self.show_line = true;
        }
        if o.show_label {
            let size_along = if left {
                self.label_size.1
            } else {
                self.label_size.0
            };
            self.padding = js_min(size_along / 2.0, MAX_OUTER_PADDING * along);
            let need = self.label_depth() + o.label_padding * 2.0;
            if need <= room {
                room -= need;
                self.show_label = true;
            }
        }
        if o.show_tick && room >= o.tick_length {
            self.show_tick = true;
            room -= o.tick_length;
        }
        if o.show_title {
            if let Some(t) = &self.title_text {
                let need = t.height + o.title_padding * 2.0;
                self.title_height = t.height;
                if need <= room {
                    room -= need;
                    self.show_title = true;
                }
            }
        }
        if left {
            self.bx.width = across - room;
            self.bx.height = along;
        } else {
            self.bx.height = across - room;
            self.bx.width = along;
        }
        self.rescale();
        (self.bx.width, self.bx.height)
    }

    fn label_depth(&self) -> f64 {
        let (w, h) = self.label_size;
        if self.position == Position::Left {
            return w;
        }
        if self.position != Position::Bottom || self.rotation == 0.0 {
            return h;
        }
        js_max(
            h,
            (jsmath::sin(self.rotation) * w).abs() + (jsmath::cos(self.rotation) * h).abs(),
        )
    }

    fn rotation_offset(&self, of_width: bool) -> f64 {
        if self.rotation == 0.0 {
            return 0.0;
        }
        let size = if of_width {
            self.label_size.0
        } else {
            self.label_size.1
        };
        (jsmath::sin(self.rotation) * size) / 2.0
    }

    /// `result`.
    fn result(&self) -> AxisLayout {
        let o = self.opts;
        let b = self.bx;
        let line = o.axis_line_width;
        let tick_len = o.tick_length;
        let line_in = if self.show_line { line } else { 0.0 };
        let reversed = self.categories.is_none() && self.position == Position::Left;
        let tick_at = |at: f64| match self.position {
            Position::Left => {
                let x = b.x + b.width - line_in;
                Segment {
                    x1: x,
                    y1: at,
                    x2: x - tick_len,
                    y2: at,
                }
            }
            Position::Bottom => {
                let y = b.y + line_in;
                Segment {
                    x1: at,
                    y1: y,
                    x2: at,
                    y2: y + tick_len,
                }
            }
            Position::Top => {
                let y = b.y + b.height - line_in;
                Segment {
                    x1: at,
                    y1: y,
                    x2: at,
                    y2: y - tick_len,
                }
            }
        };
        let tick_room = if self.show_tick { tick_len } else { 0.0 };
        let label_at = |at: f64, m: &Measured| match self.position {
            Position::Left => {
                let x = b.x + b.width - o.label_padding - tick_room - line_in;
                place(m, x, at, Anchor::End, Baseline::Middle, 0.0)
            }
            Position::Bottom => {
                let y =
                    b.y + o.label_padding + tick_room + line_in + self.rotation_offset(true).abs();
                let x = at + self.rotation_offset(false);
                place(
                    m,
                    x,
                    y,
                    Anchor::Middle,
                    Baseline::Top,
                    (self.rotation * 180.0) / std::f64::consts::PI,
                )
            }
            Position::Top => {
                let y =
                    b.y + (if self.show_title {
                        self.title_height + o.title_padding * 2.0
                    } else {
                        0.0
                    }) + o.label_padding;
                place(m, at, y, Anchor::Middle, Baseline::Top, 0.0)
            }
        };
        let mut axis_line = None;
        let mut title = None;
        let title_text = self.title_text.as_ref().filter(|_| self.show_title);
        match self.position {
            Position::Left => {
                if self.show_line {
                    let x = b.x + b.width - line / 2.0;
                    axis_line = Some(Segment {
                        x1: x,
                        y1: b.y,
                        x2: x,
                        y2: b.y + b.height,
                    });
                }
                if let Some(t) = title_text {
                    title = Some(place(
                        t,
                        b.x + o.title_padding,
                        b.y + b.height / 2.0,
                        Anchor::Middle,
                        Baseline::Top,
                        270.0,
                    ));
                }
            }
            Position::Bottom => {
                if self.show_line {
                    let y = b.y + line / 2.0;
                    axis_line = Some(Segment {
                        x1: b.x,
                        y1: y,
                        x2: b.x + b.width,
                        y2: y,
                    });
                }
                if let Some(t) = title_text {
                    title = Some(place(
                        t,
                        self.range.0 + (self.range.1 - self.range.0) / 2.0,
                        b.y + b.height - o.title_padding - self.title_height,
                        Anchor::Middle,
                        Baseline::Top,
                        0.0,
                    ));
                }
            }
            Position::Top => {
                if self.show_line {
                    let y = b.y + b.height - line / 2.0;
                    axis_line = Some(Segment {
                        x1: b.x,
                        y1: y,
                        x2: b.x + b.width,
                        y2: y,
                    });
                }
                if let Some(t) = title_text {
                    title = Some(place(
                        t,
                        b.x + b.width / 2.0,
                        b.y + o.title_padding,
                        Anchor::Middle,
                        Baseline::Top,
                        0.0,
                    ));
                }
            }
        }
        let n = self.values.len();
        let ticks = (0..n)
            .map(|i| {
                let j = if reversed { n - 1 - i } else { i };
                let at = self.scale_value(&self.values[j]);
                Tick {
                    value: self.values[j].clone(),
                    line: self.show_tick.then(|| tick_at(at)),
                    label: self.show_label.then(|| label_at(at, &self.labels[j])),
                }
            })
            .collect();
        AxisLayout {
            position: self.position,
            ast: self.ast.clone(),
            ticks,
            tick_width: o.tick_width,
            line: axis_line,
            line_width: line,
            title,
            categories: self.categories.map(<[String]>::to_vec),
            domain: self.scale_domain(),
        }
    }
}

// ---- legend and title -------------------------------------------------------------------

/// One legend row.
#[derive(Debug, Clone)]
pub(crate) struct LegendRow {
    pub index: usize,
    pub ast: String,
    pub swatch: Option<Rect>,
    pub stroke: Option<Segment>,
    pub stroke_width: f64,
    pub label: XyText,
}

struct Legend {
    named: Vec<(usize, String, bool, Measured)>,
    shown: bool,
    bx: Rect,
    marker: f64,
    marker_spacing: f64,
    item_spacing: f64,
    font_size: f64,
    padding: f64,
    line_width: f64,
}

fn extra_lines(m: &Measured) -> f64 {
    js_max(0.0, m.height - m.line_height)
}

impl Legend {
    fn calculate_space(&mut self, avail_w: f64, avail_h: f64, texts: &Texts<'_>) -> (f64, f64) {
        let n = self.named.len();
        if n == 0 {
            return (0.0, 0.0);
        }
        let measured: Vec<Measured> = self.named.iter().map(|r| r.3.clone()).collect();
        let (tw, _) = texts.max(&measured, self.font_size);
        let width = self.padding * 2.0 + self.marker + self.marker_spacing + tw;
        let mut extra = 0.0;
        for r in &self.named {
            extra += extra_lines(&r.3);
        }
        let nf = n as f64;
        let height =
            self.padding * 2.0 + nf * self.font_size + extra + (nf - 1.0) * self.item_spacing;
        if width <= avail_w && height <= avail_h {
            self.bx.width = width;
            self.bx.height = height;
            self.shown = true;
        }
        (self.bx.width, self.bx.height)
    }

    fn result(&self) -> Option<Vec<LegendRow>> {
        if !self.shown {
            return None;
        }
        let x = self.bx.x + self.padding;
        let mut y = self.bx.y + self.padding;
        let mut rows = Vec::new();
        for (index, ast, bar, text) in &self.named {
            let mid = y + self.marker / 2.0;
            let label = place(
                text,
                x + self.marker + self.marker_spacing,
                mid + extra_lines(text) / 2.0,
                Anchor::Start,
                Baseline::Middle,
                0.0,
            );
            rows.push(LegendRow {
                index: *index,
                ast: ast.clone(),
                swatch: bar.then(|| Rect::new(x, y, self.marker, self.marker)),
                stroke: (!bar).then_some(Segment {
                    x1: x,
                    y1: mid,
                    x2: x + self.marker,
                    y2: mid,
                }),
                stroke_width: if *bar { 0.0 } else { self.line_width },
                label,
            });
            y += self.font_size + extra_lines(text) + self.item_spacing;
        }
        Some(rows)
    }
}

// ---- plots ------------------------------------------------------------------------------

/// One drawn bar.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bar {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub value: f64,
}

impl Bar {
    pub(crate) fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }
}

/// `XyPlotLayout`.
#[derive(Debug, Clone)]
pub(crate) enum PlotLayout {
    Bar {
        index: usize,
        ast: String,
        bars: Vec<Bar>,
        data_labels: Vec<XyText>,
        outside: bool,
    },
    Line {
        index: usize,
        ast: String,
        runs: Vec<Vec<Point>>,
        path: String,
        stroke_width: f64,
        point_labels: Vec<XyText>,
    },
}

/// `XyChartLayout`.
pub(crate) struct Layout {
    pub use_max_width: bool,
    pub horizontal: bool,
    pub width: f64,
    pub height: f64,
    pub x_axis: AxisLayout,
    pub y_axis: AxisLayout,
    pub plots: Vec<PlotLayout>,
    pub legend: Option<Vec<LegendRow>>,
    pub title: Option<XyText>,
    pub bounds: Rect,
}

/// The span `[start, start + size]` cut to `[lo, hi]`, as `(start, size)`.
fn within(start: f64, size: f64, lo: f64, hi: f64) -> (f64, f64) {
    if start >= lo && start + size <= hi {
        return (start, size);
    }
    let a = clamp(start, lo, hi);
    (a, clamp(start + size, lo, hi) - a)
}

/// A box by its sides.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sides {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

fn in_sides(p: Point, s: &Sides) -> bool {
    p.x >= s.x0 && p.x <= s.x1 && p.y >= s.y0 && p.y <= s.y1
}

fn trivially_out(a: Point, b: Point, s: &Sides) -> bool {
    (a.x < s.x0 && b.x < s.x0)
        || (a.x > s.x1 && b.x > s.x1)
        || (a.y < s.y0 && b.y < s.y0)
        || (a.y > s.y1 && b.y > s.y1)
}

fn cross_axis(p0: f64, p1: f64, q0: f64, q1: f64, edge: f64) -> f64 {
    if p1 == q1 || p0 == q0 {
        return p1;
    }
    let from_q = (edge - q0).abs() < (edge - p0).abs();
    let t = if from_q {
        (edge / 2.0 - q0 / 2.0) / (p0 / 2.0 - q0 / 2.0)
    } else {
        (edge / 2.0 - p0 / 2.0) / (q0 / 2.0 - p0 / 2.0)
    };
    let v = if from_q {
        q1 + (p1 - q1) * t
    } else {
        p1 + (q1 - p1) * t
    };
    clamp(v, p1, q1)
}

fn clip_x(p: Point, q: Point, s: &Sides) -> Point {
    if p.x < s.x0 {
        return Point {
            x: s.x0,
            y: cross_axis(p.x, p.y, q.x, q.y, s.x0),
        };
    }
    if p.x > s.x1 {
        return Point {
            x: s.x1,
            y: cross_axis(p.x, p.y, q.x, q.y, s.x1),
        };
    }
    p
}

fn clip_y(p: Point, q: Point, s: &Sides) -> Point {
    if p.y < s.y0 {
        return Point {
            x: cross_axis(p.y, p.x, q.y, q.x, s.y0),
            y: s.y0,
        };
    }
    if p.y > s.y1 {
        return Point {
            x: cross_axis(p.y, p.x, q.y, q.x, s.y1),
            y: s.y1,
        };
    }
    p
}

/// `clipEnd`: the point and whether it moved.
fn clip_end(p: Point, q: Point, s: &Sides) -> Option<(Point, bool)> {
    let xc = clip_x(p, q, s);
    let xm = xc != p || p.x < s.x0 || p.x > s.x1;
    if trivially_out(xc, q, s) {
        return None;
    }
    let yc = clip_y(xc, q, s);
    let ym = xm || xc.y < s.y0 || xc.y > s.y1;
    if trivially_out(yc, q, s) {
        return None;
    }
    Some((yc, ym))
}

fn clip_run(run: &[Point], s: &Sides, out: &mut Vec<Vec<Point>>) {
    if run.len() == 1 {
        if in_sides(run[0], s) {
            out.push(vec![run[0]]);
        }
        return;
    }
    let mut current: Option<usize> = None;
    for i in 0..run.len() - 1 {
        let (a, b) = (run[i], run[i + 1]);
        let edge = if in_sides(a, s) && in_sides(b, s) {
            Some((a, b, true, true))
        } else if trivially_out(a, b, s) {
            None
        } else {
            clip_end(a, b, s).and_then(|(start, sm)| {
                clip_end(b, a, s).and_then(|(end, em)| {
                    (!(start.x == end.x && start.y == end.y)).then_some((start, end, !sm, !em))
                })
            })
        };
        let Some((start, end, joined, open)) = edge else {
            current = None;
            continue;
        };
        match current {
            Some(c) if joined => out[c].push(end),
            _ => {
                out.push(vec![start, end]);
                current = Some(out.len() - 1);
            }
        }
        if !open {
            current = None;
        }
    }
}

/// What `buildPlots` reads.
struct PlotCtx<'a, 'b> {
    plot: Rect,
    x_axis: &'a Axis<'b>,
    y_axis: &'a Axis<'b>,
    horizontal: bool,
    from_zero: bool,
}

fn bar_plot(p: &super::Plot, c: &PlotCtx<'_, '_>) -> Vec<Bar> {
    let b = c.plot;
    let size = js_min(c.x_axis.padding * 2.0, c.x_axis.tick_distance()) * (1.0 - BAR_PADDING);
    let right = b.x + b.width;
    let bottom = b.y + b.height;
    let axis_edge = if c.horizontal { b.x } else { bottom };
    let base = if c.from_zero {
        clamp(
            c.y_axis.scale_num(0.0),
            if c.horizontal { b.x } else { b.y },
            if c.horizontal { right } else { bottom },
        )
    } else {
        axis_edge
    };
    let mut bars = Vec::new();
    for d in &p.data {
        let Some(y) = d.y else { continue };
        let value = finite_value(y);
        let lo = c.x_axis.scale_str(&d.x) - size / 2.0;
        if c.horizontal {
            let end = clamp(c.y_axis.scale_num(value), b.x, right);
            let (y, height) = within(lo, size, b.y, bottom);
            bars.push(Bar {
                value,
                x: js_min(base, end),
                y,
                width: (end - base).abs(),
                height,
            });
        } else {
            let end = clamp(c.y_axis.scale_num(value), b.y, bottom);
            let (x, width) = within(lo, size, b.x, right);
            bars.push(Bar {
                value,
                x,
                y: js_min(base, end),
                width,
                height: (base - end).abs(),
            });
        }
    }
    bars
}

/// A line plot: its runs and its pending point labels.
fn line_plot(
    p: &super::Plot,
    c: &PlotCtx<'_, '_>,
    texts: &Texts<'_>,
) -> (Vec<Vec<Point>>, Vec<Pending>) {
    let b = c.plot;
    let sides = Sides {
        x0: b.x,
        y0: b.y,
        x1: b.x + b.width,
        y1: b.y + b.height,
    };
    let all: Vec<Option<(usize, Point)>> = p
        .data
        .iter()
        .enumerate()
        .map(|(datum, d)| {
            let y = d.y?;
            let along = c.x_axis.scale_str(&d.x);
            let across = c.y_axis.scale_num(finite_value(y));
            Some((
                datum,
                if c.horizontal {
                    Point {
                        x: across,
                        y: along,
                    }
                } else {
                    Point {
                        x: along,
                        y: across,
                    }
                },
            ))
        })
        .collect();
    let mut runs = Vec::new();
    let mut run: Vec<Point> = Vec::new();
    for q in &all {
        match q {
            Some((_, pt)) => run.push(*pt),
            None if !run.is_empty() => {
                clip_run(&run, &sides, &mut runs);
                run.clear();
            }
            None => {}
        }
    }
    if !run.is_empty() {
        clip_run(&run, &sides, &mut runs);
    }
    let mut pending = Vec::new();
    for (datum, point) in all.iter().flatten() {
        if !in_sides(*point, &sides) {
            continue;
        }
        let Some(text) = p.point_labels.as_ref().and_then(|l| l.get(*datum)) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        pending.push(Pending {
            point: *point,
            measured: texts.label(text, POINT_LABEL_FONT_SIZE),
        });
    }
    (runs, pending)
}

/// `fit`: v12's step-down from `start`, the steps that cannot fit skipped.
fn fit(start: f64, fits: impl Fn(f64) -> bool) -> f64 {
    let mut f = start;
    let mut skip = (f / 2.0).floor();
    while skip >= DATA_LABEL_STEP {
        if !fits(f - skip) {
            f -= skip;
        }
        skip = (skip / 2.0).floor();
    }
    while !fits(f) && f > 0.0 && f - DATA_LABEL_STEP != f {
        f -= DATA_LABEL_STEP;
    }
    f
}

/// A bar's fitted data label.
struct Fitted {
    bar: Bar,
    text: String,
    size: f64,
    cross_size: f64,
}

fn fitted_labels(bars: &[Bar], horizontal: bool) -> Vec<Fitted> {
    bars.iter()
        .filter(|b| b.width > 0.0 && b.height > 0.0)
        .filter_map(|&bar| {
            let text = js_number(bar.value);
            let n = text.encode_utf16().count() as f64;
            let ch = DATA_LABEL_CHAR_WIDTH;
            let cross_start = if horizontal {
                bar.height * DATA_LABEL_START
            } else {
                bar.width / (n * ch)
            };
            let fitted = if horizontal {
                fit(cross_start, |f| f * n * ch <= bar.width - DATA_LABEL_MARGIN)
            } else {
                fit(cross_start, |f| {
                    let w = f * n * ch;
                    let center = bar.x + bar.width / 2.0;
                    let across = center - w / 2.0 >= bar.x && center + w / 2.0 <= bar.x + bar.width;
                    across && bar.y + DATA_LABEL_MARGIN + f <= bar.y + bar.height
                })
            };
            let size = fitted.floor();
            (size > 0.0).then_some(Fitted {
                bar,
                text,
                size,
                cross_size: cross_start.floor(),
            })
        })
        .collect()
}

/// `layoutXyChart`.
pub(crate) fn layout(
    model: &XyChartModel,
    config: &Map,
    measurer: &Measurer,
    inline: &InlineSpans,
    family: String,
    line_width: f64,
) -> Layout {
    let o = options_of(config);
    let texts = Texts::new(model, config, measurer, inline, family);
    let horizontal = model.horizontal.unwrap_or(o.horizontal);
    let (categories, x_domain) = match &model.x_axis.data {
        XData::Band(c) => (Some(c.as_slice()), (0.0, 0.0)),
        XData::Linear(a, b) => (None, (finite_value(*a), finite_value(*b))),
    };
    let y_domain = (
        finite_value(model.y_axis.min),
        finite_value(model.y_axis.max),
    );
    let mut x_axis = Axis::new(
        categories,
        x_domain,
        &model.x_axis.title,
        model.x_axis.ast.clone(),
        &o.x_axis,
        &texts,
    );
    let mut y_axis = Axis::new(
        None,
        y_domain,
        &model.y_axis.title,
        model.y_axis.ast.clone(),
        &o.y_axis,
        &texts,
    );
    let size = o.legend_font_size;
    let mut legend = Legend {
        named: if o.show_legend {
            model
                .plots
                .iter()
                .filter(|p| !p.name.is_empty())
                .map(|p| (p.index, p.ast.clone(), p.bar, texts.label(&p.name, size)))
                .collect()
        } else {
            Vec::new()
        },
        shown: false,
        bx: Rect::default(),
        marker: size * LEGEND_MARKER,
        marker_spacing: size * LEGEND_MARKER_SPACING,
        item_spacing: size * LEGEND_ITEM_SPACING,
        font_size: size,
        padding: o.legend_padding,
        line_width,
    };
    let title_text = model
        .title
        .as_deref()
        .filter(|t| !t.is_empty())
        .map(|t| texts.label(t, o.title_font_size));

    // `allotSpace`.
    let mut width = o.width;
    let mut height = o.height;
    let mut plot_width = ((width * o.plot_reserved_space_percent) / 100.0).floor();
    let mut plot_height = ((height * o.plot_reserved_space_percent) / 100.0).floor();
    width -= plot_width;
    height -= plot_height;
    // `Title.calculateSpace`.
    let mut title_box = Rect::default();
    let mut title_shown = false;
    let mut title_width = 0.0;
    if let Some(t) = &title_text {
        let w = js_max(t.width, o.width);
        let h = t.height + 2.0 * o.title_padding;
        if h <= height && o.show_title {
            title_box.width = w;
            title_box.height = h;
            title_width = t.width;
            title_shown = true;
        }
    }
    let title_height = title_box.height;
    height -= title_height;
    let (plot_x, plot_y);
    if horizontal {
        x_axis.set_position(Position::Left);
        plot_x = x_axis.calculate_space(width, height).0;
        width -= plot_x;
        y_axis.set_position(Position::Top);
        let y_height = y_axis.calculate_space(width, height).1;
        height -= y_height;
        plot_y = title_height + y_height;
    } else {
        plot_y = title_height;
        x_axis.set_position(Position::Bottom);
        height -= x_axis.calculate_space(width, height).1;
        y_axis.set_position(Position::Left);
        plot_x = y_axis.calculate_space(width, height).0;
        width -= plot_x;
    }
    let (legend_w, legend_h) = legend.calculate_space(width, plot_height, &texts);
    width -= legend_w;
    if width > 0.0 {
        plot_width += width;
    }
    if height > 0.0 {
        plot_height += height;
    }
    // `Title.alignTo`.
    let half = js_min(title_width, o.width) / 2.0;
    let center = js_min(
        js_max((plot_x + plot_x + plot_width) / 2.0, half),
        o.width - half,
    );
    title_box.x = center - half;
    title_box.width = half * 2.0;
    legend.bx.x = plot_x + plot_width;
    legend.bx.y = plot_y + js_max((plot_height - legend_h) / 2.0, 0.0);
    if horizontal {
        y_axis.set_range((plot_x, plot_x + plot_width));
        y_axis.set_origin(plot_x, title_height);
        x_axis.set_range((plot_y, plot_y + plot_height));
        x_axis.set_origin(0.0, plot_y);
    } else {
        x_axis.set_range((plot_x, plot_x + plot_width));
        x_axis.set_origin(plot_x, plot_y + plot_height);
        y_axis.set_range((plot_y, plot_y + plot_height));
        y_axis.set_origin(0.0, plot_y);
    }
    let plot = Rect::new(plot_x, plot_y, plot_width, plot_height);
    if model.plots.iter().any(|p| p.bar) {
        x_axis.pad_for_bars();
    }

    let plots = build_plots(
        model,
        &PlotCtx {
            plot,
            x_axis: &x_axis,
            y_axis: &y_axis,
            horizontal,
            from_zero: spans_zero(y_domain),
        },
        &o,
        y_domain.0 > y_domain.1,
        &texts,
        line_width,
    );

    let title = (title_shown && title_text.is_some()).then(|| {
        let t = title_text.as_ref().unwrap_or_else(|| unreachable!());
        place(
            t,
            title_box.x + title_box.width / 2.0,
            title_box.y + title_box.height / 2.0,
            Anchor::Middle,
            Baseline::Middle,
            0.0,
        )
    });
    let mut l = Layout {
        use_max_width: o.use_max_width,
        horizontal,
        width: o.width,
        height: o.height,
        x_axis: x_axis.result(),
        y_axis: y_axis.result(),
        plots,
        legend: legend.result(),
        title,
        bounds: Rect::default(),
    };
    l.bounds = bounds_of(&l);
    l
}

fn build_plots(
    model: &XyChartModel,
    c: &PlotCtx<'_, '_>,
    o: &Options,
    y_inverted: bool,
    texts: &Texts<'_>,
    line_width: f64,
) -> Vec<PlotLayout> {
    let mut lines: Vec<LineObstacle> = Vec::new();
    let mut pending_points: Vec<(usize, Vec<Pending>)> = Vec::new();
    let mut initial_point_boxes: Vec<Rect> = Vec::new();
    let mut plots: Vec<PlotLayout> = Vec::new();
    for (i, p) in model.plots.iter().enumerate() {
        if p.bar {
            plots.push(PlotLayout::Bar {
                index: p.index,
                ast: p.ast.clone(),
                bars: bar_plot(p, c),
                data_labels: Vec::new(),
                outside: false,
            });
            continue;
        }
        let (runs, pending) = line_plot(p, c, texts);
        lines.extend(line_obstacles(&runs, line_width));
        if !pending.is_empty() {
            for pl in &pending {
                initial_point_boxes
                    .push(default_point_label(pl.point, &pl.measured, c.horizontal).bx);
            }
            pending_points.push((i, pending));
        }
        let path: String = runs.iter().map(|r| line_path(r)).collect();
        plots.push(PlotLayout::Line {
            index: p.index,
            ast: p.ast.clone(),
            runs,
            path,
            stroke_width: line_width,
            point_labels: Vec::new(),
        });
    }
    if o.show_data_label {
        with_data_labels(
            &mut plots,
            c,
            o,
            y_inverted,
            &lines,
            &initial_point_boxes,
            texts,
        );
    }
    if !pending_points.is_empty() {
        with_point_labels(
            &mut plots,
            pending_points,
            &initial_point_boxes,
            &lines,
            c,
            o,
        );
    }
    plots
}

fn with_point_labels(
    plots: &mut [PlotLayout],
    pending_points: Vec<(usize, Vec<Pending>)>,
    initial_point_boxes: &[Rect],
    lines: &[LineObstacle],
    c: &PlotCtx<'_, '_>,
    o: &Options,
) {
    let bar_label_boxes: Vec<Rect> = plots
        .iter()
        .flat_map(|p| match p {
            PlotLayout::Bar { data_labels, .. } => data_labels.iter().map(|t| t.bx).collect(),
            PlotLayout::Line { .. } => Vec::new(),
        })
        .collect();
    if bar_label_boxes.is_empty() {
        for (i, pending) in pending_points {
            if let PlotLayout::Line { point_labels, .. } = &mut plots[i] {
                *point_labels = pending
                    .iter()
                    .map(|pl| default_point_label(pl.point, &pl.measured, c.horizontal))
                    .collect();
            }
        }
        return;
    }
    let mut index = CollisionIndex::new(
        c.plot,
        c.horizontal,
        lines,
        bar_label_boxes.len() + initial_point_boxes.len(),
    );
    for b in &bar_label_boxes {
        index.add_box(*b);
    }
    let canvas = Rect::new(0.0, 0.0, o.width, o.height);
    for (i, pending) in pending_points {
        if let PlotLayout::Line { point_labels, .. } = &mut plots[i] {
            *point_labels =
                resolve_point_labels(&pending, c.horizontal, c.plot, canvas, &mut index);
        }
    }
}

fn with_data_labels(
    plots: &mut [PlotLayout],
    c: &PlotCtx<'_, '_>,
    o: &Options,
    y_inverted: bool,
    lines: &[LineObstacle],
    initial_point_boxes: &[Rect],
    texts: &Texts<'_>,
) {
    let fitted: Vec<Vec<Fitted>> = plots
        .iter()
        .map(|p| match p {
            PlotLayout::Bar { bars, .. } => fitted_labels(bars, c.horizontal),
            PlotLayout::Line { .. } => Vec::new(),
        })
        .collect();
    let all: Vec<&Fitted> = fitted.iter().flatten().collect();
    if all.is_empty() {
        return;
    }
    let non_stubs: Vec<&&Fitted> = all
        .iter()
        .filter(|f| f.size >= DATA_LABEL_MIN_SIZE || f.cross_size < DATA_LABEL_MIN_SIZE)
        .collect();
    let raw = if non_stubs.is_empty() {
        all.iter().fold(f64::INFINITY, |m, f| js_min(m, f.size))
    } else {
        non_stubs
            .iter()
            .fold(f64::INFINITY, |m, f| js_min(m, f.size))
    };
    let cap = js_max(1.0, o.y_axis.label_font_size.floor());
    let size = js_min(raw, cap);
    let prefer_outside = o.show_data_label_outside_bar;
    let mut index = CollisionIndex::new(
        c.plot,
        c.horizontal,
        lines,
        all.len() + initial_point_boxes.len(),
    );
    for b in initial_point_boxes {
        index.add_box(*b);
    }
    let all_bars: Vec<Vec<Bar>> = plots
        .iter()
        .map(|p| match p {
            PlotLayout::Bar { bars, .. } => bars.clone(),
            PlotLayout::Line { .. } => Vec::new(),
        })
        .collect();
    for (i, p) in plots.iter_mut().enumerate() {
        let items = &fitted[i];
        let PlotLayout::Bar {
            data_labels,
            outside,
            ..
        } = p
        else {
            continue;
        };
        if items.is_empty() {
            continue;
        }
        let later: Vec<Bar> = all_bars[i + 1..].iter().flatten().copied().collect();
        let later_bars = (!later.is_empty()).then(|| {
            let mut g = Grid::new(c.plot, c.horizontal, later.len());
            for b in &later {
                g.add(b.rect(), b.rect());
            }
            g
        });
        let mut labels = Vec::with_capacity(items.len());
        for f in items {
            let measured = texts.plain(&f.text, size);
            let placed = place_bar_data_label(&BarLabelInput {
                measured: &measured,
                bar: f.bar,
                horizontal: c.horizontal,
                tip_reversed: c.from_zero
                    && (if y_inverted {
                        f.bar.value > 0.0
                    } else {
                        f.bar.value < 0.0
                    }),
                prefer_outside,
                force_outside: !prefer_outside && f.size < size,
                plot: c.plot,
                index: &index,
                later_bars: later_bars.as_ref(),
            });
            index.add_box(placed.bx);
            labels.push(placed);
        }
        *data_labels = labels;
        *outside = prefer_outside;
    }
}

/// The canvas grown to cover everything drawn (D224).
fn bounds_of(l: &Layout) -> Rect {
    let mut u = RectUnion::new();
    u.add(&Rect::new(0.0, 0.0, l.width, l.height));
    let dot = |u: &mut RectUnion, x: f64, y: f64, w: f64| {
        u.add(&Rect::new(x - w / 2.0, y - w / 2.0, w, w));
    };
    let stroke = |u: &mut RectUnion, s: &Option<Segment>, w: f64| {
        if let Some(s) = s {
            dot(u, s.x1, s.y1, w);
            dot(u, s.x2, s.y2, w);
        }
    };
    let text = |u: &mut RectUnion, t: &Option<XyText>| {
        if let Some(t) = t {
            u.add(&text_bounds(t));
        }
    };
    for a in [&l.x_axis, &l.y_axis] {
        stroke(&mut u, &a.line, a.line_width);
        for t in &a.ticks {
            stroke(&mut u, &t.line, a.tick_width);
            text(&mut u, &t.label);
        }
        text(&mut u, &a.title);
    }
    for p in &l.plots {
        match p {
            PlotLayout::Bar {
                bars, data_labels, ..
            } => {
                for b in bars {
                    u.add(&b.rect());
                }
                for t in data_labels {
                    u.add(&text_bounds(t));
                }
            }
            PlotLayout::Line {
                runs,
                stroke_width,
                point_labels,
                ..
            } => {
                for r in runs {
                    for pt in r {
                        dot(&mut u, pt.x, pt.y, *stroke_width);
                    }
                }
                for t in point_labels {
                    u.add(&text_bounds(t));
                }
            }
        }
    }
    for r in l.legend.iter().flatten() {
        if let Some(s) = r.swatch {
            u.add(&s);
        }
        stroke(&mut u, &r.stroke, r.stroke_width);
        u.add(&text_bounds(&r.label));
    }
    text(&mut u, &l.title);
    u.rect()
}
