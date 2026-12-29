//! Ports `src/layout/*.ts`: places what v12's `ganttRenderer.js` drew, from the model and its
//! schedule.

use std::collections::{HashMap, HashSet};

use super::axis::{auto_ticks, interval_ticks, parse_interval, time_format, TickUnit};
use super::dates::{add, add_days, JsDate, Unit};
use super::schedule::{day_cost, is_excluded, weekend_start, LimitHit, ScheduledTask, Steps};
use super::{GanttModel, Tag};
use crate::jsmath::{cos, sin};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::entities::decode_entities;
use crate::v13::core::text::{
    label_source, layout_label, style, FontKey, LabelOptions, MeasuredLabel,
};
use crate::v13::diagrams::charts_common::font_size_px;
use crate::v13::shared::layout::{Rect, RectUnion};

// `GANTT_METRICS`.
const TITLE_TOP_MARGIN: f64 = 25.0;
const BAR_HEIGHT: f64 = 20.0;
const BAR_GAP: f64 = 4.0;
const TOP_PADDING: f64 = 50.0;
const RIGHT_PADDING: f64 = 75.0;
const LEFT_PADDING: f64 = 75.0;
const GRID_LINE_START_PADDING: f64 = 35.0;
const FONT_SIZE: f64 = 11.0;
const SECTION_FONT_SIZE: f64 = 11.0;
const NUMBER_SECTION_STYLES: f64 = 4.0;
const AXIS_FORMAT: &str = "%Y-%m-%d";
const WEEKDAY: &str = "sunday";
const WIDTH: f64 = 1200.0;
pub(crate) const BAR_RADIUS: f64 = 3.0;
const BAND_OFFSET: f64 = 2.0;
const BAND_RIGHT_TRIM: f64 = 0.5;
const MILESTONE_CENTRE: f64 = 0.5;
pub(crate) const MILESTONE_SCALE: f64 = 0.8;
const VERT_WIDTH: f64 = 0.08;
const VERT_OVERHANG: f64 = 2.0;
const VERT_LABEL_GAP: f64 = 60.0;
pub(crate) const VERT_FONT_SIZE: f64 = 15.0;
const LABEL_BASELINE_LIFT: f64 = 2.0;
const LABEL_GAP: f64 = 5.0;
const LABEL_RIGHT_ROOM: f64 = 1.5;
const SECTION_X: f64 = 10.0;
const SECTION_LINE_EM: f64 = 1.0;
const AXIS_BOTTOM_GAP: f64 = 50.0;
pub(crate) const TICK_FONT_SIZE: f64 = 10.0;
const TICK_PADDING: f64 = 3.0;
const TICK_LABEL_EM: f64 = 1.0;
const TICK_COUNT: f64 = 10.0;
const MAX_TICKS: usize = 10000;
const EXCLUDE_SPAN_MONTHS: f64 = 72.0;
pub(crate) const TITLE_FONT_SIZE: f64 = 18.0;
const WEIGHT_NORMAL: f64 = 400.0;
pub(crate) const MILESTONE_ROTATION: f64 = 45.0;
const HALF_TURN_DEGREES: f64 = 180.0;

/// `tickUnitMs`.
fn tick_unit_ms(unit: TickUnit) -> f64 {
    match unit {
        TickUnit::Millisecond => 1.0,
        TickUnit::Second => 1e3,
        TickUnit::Minute => 6e4,
        TickUnit::Hour => 3.6e6,
        TickUnit::Day => 8.64e7,
        TickUnit::Week => 6.048e8,
        TickUnit::Month | TickUnit::Year => 2.628e9,
    }
}

fn unit_name(unit: TickUnit) -> &'static str {
    match unit {
        TickUnit::Millisecond => "millisecond",
        TickUnit::Second => "second",
        TickUnit::Minute => "minute",
        TickUnit::Hour => "hour",
        TickUnit::Day => "day",
        TickUnit::Week => "week",
        TickUnit::Month => "month",
        TickUnit::Year => "year",
    }
}

/// `Math.round`.
fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// A label's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Inside,
    Right,
    Left,
}

/// `PlacedText`.
pub(crate) struct Placed {
    pub x: f64,
    pub y: f64,
    pub anchor: &'static str,
    pub text: MeasuredLabel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarKind {
    Bar,
    Milestone,
    Vert,
}

/// `GanttBar`.
pub(crate) struct Bar {
    /// The task's index, and its times.
    pub task: usize,
    pub times: (f64, f64),
    pub render_end: Option<f64>,
    pub r: Rect,
    pub id: String,
    pub ast: String,
    pub kind: BarKind,
    pub active: bool,
    pub done: bool,
    pub crit: bool,
    pub clickable: bool,
    /// The `click … href` URL, checked when drawn.
    pub href: Option<String>,
    pub slot: usize,
    pub milestone: bool,
    pub pivot: Option<(f64, f64)>,
    pub label: Placed,
    pub side: Side,
}

/// `GanttBand`.
pub(crate) struct Band {
    pub r: Rect,
    pub slot: usize,
}

/// `GanttSectionLabel`.
pub(crate) struct SectionLabel {
    pub section: String,
    pub ast: Option<String>,
    pub slot: usize,
    pub x: f64,
    pub y: f64,
    pub text: MeasuredLabel,
    pub line_height: f64,
}

/// `GanttTick`.
#[derive(Clone)]
pub(crate) struct Tick {
    pub time: f64,
    pub x: f64,
    pub label: String,
}

/// `GanttAxis`.
pub(crate) struct Axis {
    pub y1: f64,
    pub y2: f64,
    pub label_y: f64,
    pub ticks: Vec<Tick>,
}

/// `GanttToday`.
pub(crate) struct Today {
    pub x: f64,
    pub y1: f64,
    pub y2: f64,
    pub style: Option<String>,
}

/// `GanttLayout`.
pub(crate) struct GanttLayout {
    /// The first and last times shown; `None` for a chart without tasks.
    pub domain: Option<(f64, f64)>,
    /// The plot's left edge and width.
    pub plot: (f64, f64),
    pub font_size: f64,
    pub section_font_size: f64,
    pub bands: Vec<Band>,
    pub bars: Vec<Bar>,
    pub sections: Vec<SectionLabel>,
    pub excludes: Vec<Rect>,
    pub bottom_axis: Axis,
    pub top_axis: Option<Axis>,
    pub today: Option<Today>,
    pub title: Option<Placed>,
    pub bounds: Rect,
}

/// `Env`.
struct Env<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    title_top_margin: f64,
    bar_height: f64,
    top_padding: f64,
    right_padding: f64,
    left_padding: f64,
    grid_line_start_padding: f64,
    number_section_styles: f64,
    font_size: f64,
    section_font_size: f64,
    axis_format: Option<String>,
    tick_interval: Option<String>,
    weekday: Option<String>,
    top_axis: bool,
    compact: bool,
    width: f64,
    gap: f64,
    family: String,
    always: bool,
}

impl Env<'_, '_> {
    fn font(&self, size: f64) -> FontKey {
        FontKey {
            family: self.family.clone(),
            size,
            weight: WEIGHT_NORMAL,
        }
    }

    fn label(&self, text: &str, size: f64, st: u32) -> MeasuredLabel {
        let source = label_source(text, false, self.always);
        layout_label(
            &source.text,
            &self.font(size),
            f64::INFINITY,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                style: st,
                keep_words: false,
                inline: Some(&self.ctx.inline),
            },
        )
    }

    fn section_label(&self, text: &str) -> MeasuredLabel {
        self.label(&v12_close_breaks(text), self.section_font_size, 0)
    }

    fn tick_label(&self, text: &str) -> MeasuredLabel {
        let font = self.font(TICK_FONT_SIZE);
        let inline = &self.ctx.inline;
        let mut lit = String::new();
        let mut rest = text;
        // A formula stays as it is.
        while let Some((open, len)) = math_span(rest) {
            let span = &rest[open..open + len];
            escape_tick(&rest[..open], &mut lit);
            let boxed = inline.extract(span, &font, &self.ctx.measurer);
            if boxed.is_some_and(|b| b.boxes.len() == 1 && b.source.chars().count() == 1) {
                lit.push_str(span);
            } else {
                escape_tick(span, &mut lit);
            }
            rest = &rest[open + len..];
        }
        escape_tick(rest, &mut lit);
        layout_label(
            &lit,
            &font,
            f64::INFINITY,
            &self.ctx.measurer,
            LabelOptions {
                inline: Some(inline),
                ..LabelOptions::default()
            },
        )
    }
}

/// The first `$$…$$` of `text`: where it starts and its length.
fn math_span(text: &str) -> Option<(usize, usize)> {
    let open = text.find("$$")?;
    let len = text[open + 2..].find("$$")?;
    Some((open, len + 4))
}

/// `escaped`: what core's label layout would read, written so that it is text.
fn escape_tick(part: &str, out: &mut String) {
    let decoded = decode_entities(part);
    let mut chars = decoded.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '\\' if chars.peek() == Some(&'n') => out.push_str("&#92;"),
            _ => out.push(c),
        }
    }
}

/// `</br>` (any case, blanks, an optional `/`) as `<br>`.
fn v12_close_breaks(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut run = 0;
    while i < b.len() {
        if b[i] == b'<'
            && b.get(i + 1) == Some(&b'/')
            && b.get(i + 2).is_some_and(|c| c.eq_ignore_ascii_case(&b'b'))
            && b.get(i + 3).is_some_and(|c| c.eq_ignore_ascii_case(&b'r'))
        {
            let mut j = i + 4;
            while j < b.len() {
                let c = text[j..].chars().next().unwrap_or('x');
                if crate::v13::core::svg::style::is_js_space(c) {
                    j += c.len_utf8();
                } else {
                    break;
                }
            }
            if b.get(j) == Some(&b'/') {
                j += 1;
            }
            if b.get(j) == Some(&b'>') {
                out.push_str(&text[run..i]);
                out.push_str("<br>");
                i = j + 1;
                run = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[run..]);
    out
}

/// `lengthReader`: a finite number of at least `min`, else the fallback.
fn length_of(v: Option<&Value>, fallback: f64, min: f64) -> f64 {
    match v {
        Some(Value::Num(n)) if n.is_finite() && *n >= min => *n,
        _ => fallback,
    }
}

fn size_of(v: Option<&Value>, fallback: f64, base: f64) -> f64 {
    if v.is_none() {
        return fallback;
    }
    match font_size_px(v, base) {
        Some(px) if px.is_finite() && px > 0.0 => px,
        _ => fallback,
    }
}

fn text_of(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn env_of<'a, 'c>(ctx: &'a RenderContext<'c>) -> Env<'a, 'c> {
    let conf = |k: &str| ctx.config.at(&format!("gantt.{k}"));
    let base = ctx.theme.number("fontSize");
    let family = ctx.theme.value("fontFamily");
    let font_size = size_of(conf("fontSize"), FONT_SIZE, base);
    let section_font_size = size_of(conf("sectionFontSize"), SECTION_FONT_SIZE, base);
    let width = match conf("useWidth") {
        Some(v) => length_of(Some(v), WIDTH, 0.0),
        None => WIDTH,
    };
    let bar_height = length_of(conf("barHeight"), BAR_HEIGHT, 0.0);
    let bar_gap = length_of(conf("barGap"), BAR_GAP, 0.0);
    Env {
        ctx,
        title_top_margin: length_of(conf("titleTopMargin"), TITLE_TOP_MARGIN, 0.0),
        bar_height,
        top_padding: length_of(conf("topPadding"), TOP_PADDING, 0.0),
        right_padding: length_of(conf("rightPadding"), RIGHT_PADDING, 0.0),
        left_padding: length_of(conf("leftPadding"), LEFT_PADDING, 0.0),
        grid_line_start_padding: length_of(
            conf("gridLineStartPadding"),
            GRID_LINE_START_PADDING,
            0.0,
        ),
        number_section_styles: length_of(conf("numberSectionStyles"), NUMBER_SECTION_STYLES, 1.0)
            .floor(),
        font_size,
        section_font_size,
        axis_format: text_of(conf("axisFormat")),
        tick_interval: text_of(conf("tickInterval")),
        weekday: text_of(conf("weekday")),
        top_axis: matches!(conf("topAxis"), Some(Value::Bool(true))),
        compact: matches!(conf("displayMode"), Some(Value::Str(s)) if s == "compact"),
        width,
        gap: bar_height + bar_gap,
        family,
        always: matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true))),
    }
}

fn is_vert(model: &GanttModel, t: &ScheduledTask) -> bool {
    model.tasks[t.index].has(Tag::Vert)
}

fn resolved(t: &ScheduledTask) -> bool {
    t.start.is_some() && t.end.is_some()
}

/// `Rows`.
struct Rows {
    count: usize,
    of: HashMap<usize, usize>,
    sections: Vec<(String, usize)>,
}

/// `isIndex`: an array index key.
fn is_index(k: &str) -> bool {
    let ok =
        k == "0" || (!k.starts_with('0') && !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()));
    ok && k.len() <= 10 && k.parse::<u64>().is_ok_and(|v| v <= (1u64 << 32) - 2)
}

/// `objectKeyOrder`.
fn object_key_order(keys: &[String]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut set = HashSet::new();
    for k in keys {
        if set.insert(k.clone()) {
            seen.push(k.clone());
        }
    }
    let mut indexes: Vec<String> = seen.iter().filter(|k| is_index(k)).cloned().collect();
    indexes.sort_by_key(|k| k.parse::<u64>().unwrap_or(0));
    indexes.extend(seen.into_iter().filter(|k| !is_index(k)));
    indexes
}

fn rows_of(model: &GanttModel, plain: &[&ScheduledTask], names: &[String], compact: bool) -> Rows {
    let mut of = HashMap::new();
    if !compact {
        for t in plain {
            of.insert(t.index, t.order.max(0) as usize);
        }
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut keys = Vec::new();
        for t in plain {
            let n = &names[t.index];
            *counts.entry(n.as_str()).or_insert(0) += 1;
            keys.push(n.clone());
        }
        let sections = object_key_order(&keys)
            .into_iter()
            .map(|k| {
                let c = counts[k.as_str()];
                (k, c)
            })
            .collect();
        return Rows {
            count: plain.len(),
            of,
            sections,
        };
    }
    let _ = model;
    let mut groups: HashMap<String, Vec<&ScheduledTask>> = HashMap::new();
    let mut keys = Vec::new();
    for t in plain {
        let name = names[t.index].clone();
        keys.push(name.clone());
        let list = groups.entry(name).or_default();
        if resolved(t) {
            list.push(t);
        }
    }
    let mut sections = Vec::new();
    let mut offset = 0;
    for name in object_key_order(&keys) {
        let tasks = &groups[&name];
        let lanes = max_intersections(tasks, offset, &mut of) + 1;
        sections.push((name, lanes));
        offset += lanes;
    }
    Rows {
        count: offset,
        of,
        sections,
    }
}

fn max_intersections(
    tasks: &[&ScheduledTask],
    offset: usize,
    of: &mut HashMap<usize, usize>,
) -> usize {
    let mut lanes: Vec<f64> = Vec::new();
    let mut sorted: Vec<&ScheduledTask> = tasks.to_vec();
    sorted.sort_by(|a, b| {
        let d = a.start.unwrap_or(0.0) - b.start.unwrap_or(0.0);
        if d != 0.0 && !d.is_nan() {
            d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            a.order.cmp(&b.order)
        }
    });
    let mut max = 0;
    for t in sorted {
        let start = t.start.unwrap_or(f64::NAN);
        let lane = lanes
            .iter()
            .position(|&end| start >= end)
            .unwrap_or(lanes.len());
        if lane == lanes.len() {
            lanes.push(t.end.unwrap_or(f64::NAN));
        } else {
            lanes[lane] = t.end.unwrap_or(f64::NAN);
        }
        of.insert(t.index, lane + offset);
        max = max.max(lane);
    }
    max
}

/// v12's `taskCompare` sort: by start, stable; unresolved tasks compare equal.
fn by_start<'a>(tasks: &[&'a ScheduledTask]) -> Vec<&'a ScheduledTask> {
    let mut v = tasks.to_vec();
    v.sort_by(|a, b| match (a.start, b.start) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        _ => std::cmp::Ordering::Equal,
    });
    v
}

struct Chart<'m, 'a, 'c> {
    env: Env<'a, 'c>,
    model: &'m GanttModel,
    names: Vec<String>,
    w: f64,
    h: f64,
    plot_width: f64,
    rows: Rows,
    plain: Vec<&'m ScheduledTask>,
    domain: Option<(f64, f64)>,
    categories: HashMap<String, usize>,
    bounds: RectUnion,
}

impl Chart<'_, '_, '_> {
    fn slot(&self, section: &str) -> usize {
        self.categories
            .get(section)
            .map_or(0, |&i| (i as f64 % self.env.number_section_styles) as usize)
    }

    fn scale(&self, t: f64) -> f64 {
        match self.domain {
            Some((s, e)) if e - s != 0.0 => round(self.plot_width * ((t - s) / (e - s))),
            _ => round(self.plot_width / 2.0),
        }
    }

    fn point(&mut self, x: f64, y: f64) {
        self.bounds.add(&Rect::new(x, y, 0.0, 0.0));
    }

    fn text(&mut self, p: &Placed) {
        let w = p.text.width;
        let shift = match p.anchor {
            "start" => 0.0,
            "middle" => w / 2.0,
            _ => w,
        };
        self.bounds.add(&Rect::new(
            p.x - shift,
            p.y - p.text.baseline,
            w,
            p.text.height,
        ));
    }
}

/// `domainOf`.
fn domain_of(model: &GanttModel) -> Option<(f64, f64)> {
    if !model.plan.iter().any(|t| !is_vert(model, t) && resolved(t)) {
        return None;
    }
    let mut start = f64::INFINITY;
    let mut end = f64::NEG_INFINITY;
    for t in &model.plan {
        if let Some(s) = t.start {
            start = js_min(start, s);
        }
        if let Some(e) = t.end {
            end = js_max(end, e);
        }
    }
    Some((start, end))
}

/// `spanOf`.
fn span_of(model: &GanttModel) -> Option<(f64, f64)> {
    let mut start: Option<f64> = None;
    let mut end: Option<f64> = None;
    for t in &model.plan {
        if let Some(s) = t.start {
            if start.is_none_or(|x| s < x) {
                start = Some(s);
            }
        }
        if let Some(e) = t.end {
            if end.is_none_or(|x| e > x) {
                end = Some(e);
            }
        }
    }
    Some((start?, end?))
}

/// The days `excludesOf` walks, or `None` when it draws nothing.
fn exclude_span(model: &GanttModel) -> Option<(f64, f64)> {
    if model.excludes.is_empty() && model.includes.is_empty() {
        return None;
    }
    domain_of(model)?;
    let (start, end) = span_of(model)?;
    if add(JsDate::new(start), EXCLUDE_SPAN_MONTHS, Unit::Mo).time() <= end {
        return None;
    }
    Some((start, end))
}

/// The work `excludesOf` takes on the schedule's counter.
pub(crate) fn exclude_work(model: &GanttModel, steps: &mut Steps) -> Result<(), LimitHit> {
    let Some((start, end)) = exclude_span(model) else {
        return Ok(());
    };
    let cost = day_cost(&model.date_format);
    let mut d = JsDate::new(start);
    while d.time() <= end {
        steps.take(cost)?;
        d = add_days(d, 1.0);
    }
    Ok(())
}

fn excludes_of(c: &mut Chart<'_, '_, '_>) -> Vec<Rect> {
    let model = c.model;
    let Some((start, end)) = exclude_span(model) else {
        return Vec::new();
    };
    let includes: HashSet<&str> = model.includes.iter().map(String::as_str).collect();
    let excludes: HashSet<&str> = model.excludes.iter().map(String::as_str).collect();
    let weekend = weekend_start(model.weekend_friday);
    let lp = c.env.left_padding;
    let y = c.env.grid_line_start_padding;
    let height = c.h - c.env.top_padding - c.env.grid_line_start_padding;
    let plot_left = lp;
    let plot_right = lp + c.plot_width;
    let mut out = Vec::new();
    let mut run: Option<(JsDate, JsDate)> = None;
    let mut d = JsDate::new(start);
    while d.time() <= end {
        if is_excluded(d, &model.date_format, &includes, &excludes, weekend) {
            run = Some((run.map_or(d, |r| r.0), d));
            d = add_days(d, 1.0);
            continue;
        }
        if let Some((a, b)) = run.take() {
            let mut from = a;
            from.set_hours(0.0, 0.0, 0.0, 0.0);
            let mut to = b;
            to.set_hours(23.0, 59.0, 59.0, 999.0);
            let left = js_max(c.scale(from.time()) + lp, plot_left);
            let right = js_min(c.scale(to.time()) + lp, plot_right);
            if right > left {
                let r = Rect::new(left, y, right - left, height);
                c.bounds.add(&r);
                out.push(r);
            }
        }
        d = add_days(d, 1.0);
    }
    out
}

/// `bandsOf`.
fn bands_of(c: &mut Chart<'_, '_, '_>) -> Vec<Band> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in by_start(&c.plain) {
        let Some(&row) = c.rows.of.get(&t.index) else {
            continue;
        };
        if !seen.insert(row) {
            continue;
        }
        let r = Rect::new(
            0.0,
            row as f64 * c.env.gap + c.env.top_padding - BAND_OFFSET,
            c.w - c.env.right_padding * BAND_RIGHT_TRIM,
            c.env.gap,
        );
        c.point(r.x, r.y);
        c.point(r.x + r.width, r.y + r.height);
        let slot = c.slot(&c.names[t.index]);
        out.push(Band { r, slot });
    }
    out
}

/// `sectionsOf`.
fn sections_of(c: &mut Chart<'_, '_, '_>) -> Vec<SectionLabel> {
    let mut counts: Vec<(String, usize)> = c.rows.sections.clone();
    let mut asts: HashMap<String, String> = HashMap::new();
    // Text also names the sections of markers.
    let plan: Vec<&ScheduledTask> = if c.env.ctx.units.cells {
        c.model.plan.iter().collect()
    } else {
        c.plain.clone()
    };
    for t in &plan {
        let Some(s) = c.model.tasks[t.index]
            .section
            .and_then(|i| c.model.sections.get(i))
        else {
            continue;
        };
        if asts.contains_key(&s.text) {
            continue;
        }
        asts.insert(s.text.clone(), s.ast.clone());
        if !counts.iter().any(|(n, _)| *n == s.text) {
            counts.push((s.text.clone(), 0));
        }
    }
    let gap = c.env.gap;
    let mut before = 0usize;
    let mut out = Vec::new();
    for (name, n) in counts {
        let y = (n as f64 * gap) / 2.0 + before as f64 * gap + c.env.top_padding;
        before += n;
        let text = c.env.section_label(&name);
        let line_height = SECTION_LINE_EM * c.env.section_font_size;
        let pitch = (text.lines.len().max(1) - 1) as f64 * line_height;
        let top = y - pitch / 2.0 - text.line_height / 2.0;
        c.bounds.add(&Rect::new(
            SECTION_X,
            top,
            text.width,
            pitch + text.line_height,
        ));
        out.push(SectionLabel {
            ast: asts.get(&name).cloned(),
            slot: c.slot(&name),
            section: name,
            x: SECTION_X,
            y,
            text,
            line_height,
        });
    }
    out
}

struct Span<'t> {
    t: &'t ScheduledTask,
    kind: BarKind,
    milestone: bool,
    row: usize,
    start: f64,
    end: f64,
    render_end: f64,
    clickable: bool,
}

fn rect_of(c: &Chart<'_, '_, '_>, s: &Span<'_>) -> Rect {
    let env = &c.env;
    let lp = env.left_padding;
    let shift = MILESTONE_CENTRE * (s.end - s.start) - MILESTONE_CENTRE * env.bar_height;
    let x = if s.milestone {
        s.start + lp + shift
    } else {
        s.start + lp
    };
    if s.kind == BarKind::Vert {
        return Rect::new(
            x,
            env.grid_line_start_padding,
            if s.milestone {
                env.bar_height
            } else {
                VERT_WIDTH * env.bar_height
            },
            c.rows.count as f64 * env.gap + VERT_OVERHANG * env.bar_height,
        );
    }
    let y = s.row as f64 * env.gap + env.top_padding;
    if s.milestone {
        return Rect::new(x, y, env.bar_height, env.bar_height);
    }
    Rect::new(
        s.start + lp,
        y,
        js_max(0.0, s.render_end - s.start),
        env.bar_height,
    )
}

fn label_of(c: &Chart<'_, '_, '_>, s: &Span<'_>) -> (Placed, Side) {
    let env = &c.env;
    let lp = env.left_padding;
    let size = if s.kind == BarKind::Vert {
        VERT_FONT_SIZE
    } else {
        env.font_size
    };
    let st =
        (if s.clickable { style::BOLD } else { 0 }) | (if s.milestone { style::ITALIC } else { 0 });
    let text = env.label(&c.model.tasks[s.t.index].text, size, st);
    let tw = text.width;
    let outside = |end_x: f64| {
        if end_x + tw + LABEL_RIGHT_ROOM * lp > c.w {
            Side::Left
        } else {
            Side::Right
        }
    };
    let class_end = if s.milestone {
        s.start + env.bar_height
    } else if s.kind == BarKind::Vert {
        s.end
    } else {
        s.render_end
    };
    let side = if tw > class_end - s.start {
        outside(class_end)
    } else {
        Side::Inside
    };
    if s.kind == BarKind::Vert {
        let y = env.grid_line_start_padding + c.rows.count as f64 * env.gap + VERT_LABEL_GAP;
        return (
            Placed {
                x: s.start + lp,
                y,
                anchor: "middle",
                text,
            },
            side,
        );
    }
    let mut start_x = s.start;
    let mut end_x = s.render_end;
    if s.milestone {
        start_x += MILESTONE_CENTRE * (s.end - s.start) - MILESTONE_CENTRE * env.bar_height;
        end_x = start_x + env.bar_height;
    }
    let mut x = (end_x - start_x) / 2.0 + start_x + lp;
    if tw > end_x - start_x {
        x = if outside(end_x) == Side::Left {
            start_x + lp - LABEL_GAP
        } else {
            end_x + lp + LABEL_GAP
        };
    }
    let lift = (text.lines.len().max(1) - 1) as f64 * text.line_height / 2.0;
    let y = s.row as f64 * env.gap
        + env.bar_height / 2.0
        + (env.font_size / 2.0 - LABEL_BASELINE_LIFT)
        + env.top_padding
        - lift;
    let anchor = match side {
        Side::Inside => "middle",
        Side::Right => "start",
        Side::Left => "end",
    };
    (Placed { x, y, anchor, text }, side)
}

fn pivot_of(c: &Chart<'_, '_, '_>, s: &Span<'_>) -> (f64, f64) {
    let row = if s.kind == BarKind::Vert {
        -1.0
    } else {
        s.row as f64
    };
    (
        s.start + c.env.left_padding + MILESTONE_CENTRE * (s.end - s.start),
        row * c.env.gap + c.env.top_padding + c.env.bar_height / 2.0,
    )
}

fn turned(c: &mut Chart<'_, '_, '_>, r: &Rect, o: (f64, f64)) {
    let a = (MILESTONE_ROTATION / HALF_TURN_DEGREES) * std::f64::consts::PI;
    let k = MILESTONE_SCALE;
    let (ca, sa) = (cos(a), sin(a));
    for (px, py) in [
        (r.x, r.y),
        (r.x + r.width, r.y),
        (r.x, r.y + r.height),
        (r.x + r.width, r.y + r.height),
    ] {
        let dx = px - o.0;
        let dy = py - o.1;
        c.point(o.0 + k * (dx * ca - dy * sa), o.1 + k * (dx * sa + dy * ca));
    }
}

/// `clickTargets`: for each click, the task each id names (the latest written before it).
pub(crate) fn click_targets(model: &GanttModel) -> Vec<Vec<Option<usize>>> {
    let mut latest: HashMap<&str, usize> = HashMap::new();
    let mut t = 0;
    model
        .clicks
        .iter()
        .map(|click| {
            while t < model.tasks.len() && model.tasks[t].range_start < click.range_start {
                if model.tasks[t].id != "__proto__" {
                    latest.insert(model.tasks[t].id.as_str(), t);
                }
                t += 1;
            }
            click
                .ids
                .iter()
                .map(|id| latest.get(id.as_str()).copied())
                .collect()
        })
        .collect()
}

fn bars_of(c: &mut Chart<'_, '_, '_>) -> Vec<Bar> {
    let model = c.model;
    let mut clickable = HashSet::new();
    let mut links: HashMap<&str, &str> = HashMap::new();
    for (i, targets) in click_targets(model).into_iter().enumerate() {
        let click = &model.clicks[i];
        for (k, at) in targets.into_iter().enumerate() {
            let Some(at) = at else { continue };
            clickable.insert(at);
            if let Some(h) = &click.href {
                links.insert(click.ids[k].as_str(), h.as_str());
            }
        }
    }
    let resolved_tasks: Vec<&ScheduledTask> = model.plan.iter().filter(|t| resolved(t)).collect();
    let sorted = by_start(&resolved_tasks);
    let mut order: Vec<&ScheduledTask> = sorted
        .iter()
        .filter(|t| !is_vert(model, t))
        .copied()
        .collect();
    order.extend(sorted.iter().filter(|t| is_vert(model, t)).copied());
    let mut out = Vec::new();
    for t in order {
        let task = &model.tasks[t.index];
        let kind = if task.has(Tag::Vert) {
            BarKind::Vert
        } else if task.has(Tag::Milestone) {
            BarKind::Milestone
        } else {
            BarKind::Bar
        };
        let row = c.rows.of.get(&t.index).copied();
        if kind != BarKind::Vert && row.is_none() {
            continue;
        }
        let (start, end) = (t.start.unwrap_or(f64::NAN), t.end.unwrap_or(f64::NAN));
        let span = Span {
            t,
            kind,
            milestone: task.has(Tag::Milestone),
            row: row.unwrap_or(0),
            start: c.scale(start),
            end: c.scale(end),
            render_end: c.scale(t.render_end.unwrap_or(end)),
            clickable: clickable.contains(&t.index),
        };
        let r = rect_of(c, &span);
        let (label, side) = label_of(c, &span);
        c.bounds.add(&r);
        let pivot = span.milestone.then(|| pivot_of(c, &span));
        if let Some(p) = pivot {
            turned(c, &r, p);
        }
        let href = if span.clickable {
            links.get(task.id.as_str()).map(|h| h.to_string())
        } else {
            None
        };
        c.text(&label);
        let slot = c.slot(&c.names[t.index]);
        out.push(Bar {
            task: t.index,
            times: (start, end),
            render_end: t.render_end,
            r,
            id: task.id.clone(),
            ast: task.ast.clone(),
            kind,
            active: task.has(Tag::Active),
            done: task.has(Tag::Done),
            crit: task.has(Tag::Crit),
            clickable: span.clickable,
            href,
            slot,
            milestone: span.milestone,
            pivot,
            label,
            side,
        });
    }
    out
}

/// `axisFormatOf`.
fn axis_format_of(c: &Chart<'_, '_, '_>) -> String {
    if !c.model.axis_format.is_empty() {
        return c.model.axis_format.clone();
    }
    if c.model.date_format == "D" {
        return "%d".into();
    }
    c.env
        .axis_format
        .clone()
        .unwrap_or_else(|| AXIS_FORMAT.into())
}

fn tick_times(c: &Chart<'_, '_, '_>, start: f64, end: f64) -> Vec<f64> {
    let auto = || {
        if start > end {
            let mut v = auto_ticks(end, start, TICK_COUNT);
            v.reverse();
            v
        } else {
            auto_ticks(start, end, TICK_COUNT)
        }
    };
    let interval = match &c.model.tick_interval {
        Some(i) if !i.is_empty() => Some(i.clone()),
        _ => c.env.tick_interval.clone(),
    };
    let Some((every, unit)) = interval.as_deref().and_then(parse_interval) else {
        return auto();
    };
    if unit == TickUnit::Year {
        return auto();
    }
    let estimate = if start > end {
        f64::INFINITY
    } else {
        ((end - start) / (tick_unit_ms(unit) * every)).ceil()
    };
    if estimate <= MAX_TICKS as f64 {
        let weekday = c
            .model
            .weekday
            .clone()
            .or_else(|| c.env.weekday.clone())
            .unwrap_or_else(|| WEEKDAY.into());
        let _ = unit_name(unit);
        if let Some(times) = interval_ticks(every, unit, &weekday, start, end, MAX_TICKS) {
            return times;
        }
    }
    auto()
}

fn ticks_for(c: &Chart<'_, '_, '_>) -> Vec<Tick> {
    let Some((start, end)) = c.domain else {
        return Vec::new();
    };
    let format = axis_format_of(c);
    tick_times(c, start, end)
        .into_iter()
        .map(|time| {
            let label = time_format(&format, JsDate::new(time));
            Tick {
                time,
                x: c.scale(time) + c.env.left_padding,
                label,
            }
        })
        .collect()
}

fn axis_bounds(c: &mut Chart<'_, '_, '_>, axis: &Axis, ascent: f64, line_height: f64) {
    for t in &axis.ticks {
        c.point(t.x, axis.y1);
        c.point(t.x, axis.y2);
        let width = c.env.tick_label(&t.label).width;
        c.bounds.add(&Rect::new(
            t.x - width / 2.0,
            axis.label_y - ascent,
            width,
            line_height,
        ));
    }
}

fn axes_of(c: &mut Chart<'_, '_, '_>) -> (Axis, Option<Axis>) {
    let metrics = c.env.ctx.measurer.metrics(&c.env.font(TICK_FONT_SIZE));
    let ticks = ticks_for(c);
    let y = c.h - AXIS_BOTTOM_GAP;
    let grid = c.h - c.env.top_padding - c.env.grid_line_start_padding;
    let has = !ticks.is_empty();
    let bottom = Axis {
        y1: y,
        y2: if has { y - grid } else { y },
        label_y: y + TICK_PADDING + TICK_LABEL_EM * TICK_FONT_SIZE,
        ticks: ticks.clone(),
    };
    axis_bounds(c, &bottom, metrics.ascent, metrics.line_height);
    if !c.env.top_axis && !c.model.top_axis {
        return (bottom, None);
    }
    let top = c.env.top_padding;
    let top_axis = Axis {
        y1: top,
        y2: if has { top + grid } else { top },
        label_y: top - TICK_PADDING,
        ticks,
    };
    axis_bounds(c, &top_axis, metrics.ascent, metrics.line_height);
    (bottom, Some(top_axis))
}

fn today_of(c: &mut Chart<'_, '_, '_>) -> Option<Today> {
    let (s, e) = c.domain?;
    let marker = &c.model.today_marker;
    if marker == "off" {
        return None;
    }
    let now = c.model.now;
    let (lo, hi) = (js_min(s, e), js_max(s, e));
    if now < lo || now > hi {
        return None;
    }
    let today = Today {
        x: c.scale(now) + c.env.left_padding,
        y1: c.env.title_top_margin,
        y2: c.h - c.env.title_top_margin,
        style: (!marker.is_empty()).then(|| marker.clone()),
    };
    c.point(today.x, today.y1);
    c.point(today.x, today.y2);
    Some(today)
}

fn title_of(c: &mut Chart<'_, '_, '_>) -> Option<Placed> {
    let raw = c.model.title.as_deref()?;
    if crate::v13::core::svg::style::js_trim(raw).is_empty() {
        return None;
    }
    let text = c.env.label(raw, TITLE_FONT_SIZE, 0);
    let y = c.env.title_top_margin - (text.lines.len().max(1) - 1) as f64 * text.line_height;
    let title = Placed {
        x: c.w / 2.0,
        y,
        anchor: "middle",
        text,
    };
    c.text(&title);
    Some(title)
}

/// `layoutGantt`.
pub(crate) fn layout(model: &GanttModel, ctx: &RenderContext<'_>) -> GanttLayout {
    let env = env_of(ctx);
    let names: Vec<String> = model
        .tasks
        .iter()
        .map(|t| {
            t.section
                .and_then(|s| model.sections.get(s))
                .map_or_else(String::new, |s| s.text.clone())
        })
        .collect();
    let plain: Vec<&ScheduledTask> = model.plan.iter().filter(|t| !is_vert(model, t)).collect();
    let rows = rows_of(model, &plain, &names, env.compact);
    let w = env.width;
    let h = 2.0 * env.top_padding + rows.count as f64 * env.gap;
    let plot_width = w - env.left_padding - env.right_padding;
    let mut categories = HashMap::new();
    for t in &plain {
        let n = categories.len();
        categories.entry(names[t.index].clone()).or_insert(n);
    }
    let domain = domain_of(model);
    let mut bounds = RectUnion::new();
    bounds.add(&Rect::new(0.0, 0.0, 0.0, 0.0));
    bounds.add(&Rect::new(w, h, 0.0, 0.0));
    let mut c = Chart {
        env,
        model,
        names,
        w,
        h,
        plot_width,
        rows,
        plain,
        domain,
        categories,
        bounds,
    };
    let sections = sections_of(&mut c);
    let bands = bands_of(&mut c);
    let excludes = if c.domain.is_some() {
        excludes_of(&mut c)
    } else {
        Vec::new()
    };
    let bars = if c.domain.is_some() {
        bars_of(&mut c)
    } else {
        Vec::new()
    };
    let (bottom_axis, top_axis) = axes_of(&mut c);
    let today = today_of(&mut c);
    let title = title_of(&mut c);
    GanttLayout {
        domain: c.domain,
        plot: (c.env.left_padding, c.plot_width),
        font_size: c.env.font_size,
        section_font_size: c.env.section_font_size,
        bands,
        bars,
        sections,
        excludes,
        bottom_axis,
        top_axis,
        today,
        title,
        bounds: c.bounds.rect(),
    }
}
