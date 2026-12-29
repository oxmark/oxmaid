//! Lays out a timeline. Ports `src/layout/{layout,env,metrics,lr,td,finish,types}.ts` of
//! `@mermaid-js/diagram-timeline` (warnings are dropped).

use std::collections::HashMap;

use super::{TimelineModel, TimelinePeriod};
use crate::jsmath;
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::diagrams::charts_common::{font_size_px, string_number};
use crate::v13::shared::layout::{Rect, RectUnion};

// `TIMELINE_METRICS.common`.
const ORIGIN_X: f64 = 50.0;
const ORIGIN_Y: f64 = 50.0;
const HEIGHT_EM: f64 = 1.1 * 0.5;
const FONT_SIZE: f64 = 16.0;
const TITLE_BASELINE: f64 = 20.0;
pub(super) const TITLE_FONT_SIZE: &str = "4ex";
pub(super) const TITLE_FONT_WEIGHT: f64 = 700.0;
const TITLE_REFERENCE_FONT_SIZE: f64 = 16.0;
const MIN_WRAP: f64 = 1.0;
const AXIS_WIDTH: f64 = 4.0;
const CONNECTOR_WIDTH: f64 = 2.0;
const RULE_WIDTH: f64 = 3.0;
const GRADIENT_WIDTH: f64 = 2.0;
const ARROW_BACK: f64 = 5.0;
const ARROW_AHEAD: f64 = 1.0;
const ARROW_HALF: f64 = 2.0;
const LEFT_MARGIN: f64 = 150.0;
const PADDING: f64 = 50.0;

// `TIMELINE_METRICS.lr`.
const LR_WRAP: f64 = 150.0;
const LR_PADDING: f64 = 20.0;
const LR_FLOOR_EXTRA: f64 = 20.0;
const LR_PITCH: f64 = 200.0;
const LR_SECTION_TRIM: f64 = 50.0;
const LR_SECTION_GAP: f64 = 50.0;
const LR_AXIS_GAP: f64 = 50.0;
const LR_EVENT_LEAD: f64 = 200.0;
const LR_EVENT_AXIS_GAP: f64 = 50.0;
const LR_EVENT_MIN_HEIGHT: f64 = 50.0;
const LR_EVENT_GAP: f64 = 10.0;
const LR_AXIS_END_MARGINS: f64 = 3.0;

// `TIMELINE_METRICS.td`.
const TD_PERIOD_WRAP: f64 = 200.0;
const TD_EVENT_WRAP: f64 = 300.0;
const TD_PADDING: f64 = 5.0;
const TD_TASK_AXIS_GAP: f64 = 20.0;
const TD_EVENT_AXIS_GAP: f64 = 50.0;
const TD_EVENT_GAP: f64 = 10.0;
const TD_SECTION_TASK_GAP: f64 = 20.0;
const TD_ROW_GAP: f64 = 30.0;
const TD_SECTION_MIN_WRAP: f64 = 50.0;
const TD_AXIS_TOP_EM: f64 = 2.0;
const TD_AXIS_BOTTOM_EM: f64 = 0.5;
const TD_AXIS_BOTTOM_PAD: f64 = 20.0;

const WEIGHT_NORMAL: f64 = 400.0;
const WEIGHT_BOLD: f64 = 700.0;

#[derive(Debug, Clone, Copy)]
pub(super) struct Point {
    pub x: f64,
    pub y: f64,
}

/// `PlacedLabel`.
pub(super) struct Placed {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: MeasuredLabel,
}

/// `TimelineBox` (with the section and period extras).
pub(super) struct TBox {
    pub ast: String,
    pub slot: usize,
    pub label: MeasuredLabel,
    pub padding: f64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl TBox {
    fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }
}

pub(super) struct PeriodLayout {
    pub b: TBox,
    pub events: Vec<TBox>,
}

/// `Arrowhead`.
pub(super) struct Arrowhead {
    pub tip: Point,
    pub left: Point,
    pub right: Point,
}

/// `TimelineLine`.
pub(super) struct Line {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub width: f64,
    pub arrow: Arrowhead,
}

/// `TimelineConnector`.
pub(super) struct Connector {
    pub line: Line,
    pub period: usize,
    pub event: Option<usize>,
}

/// `TimelineLayout`.
pub(super) struct TimelineLayout {
    pub td: bool,
    pub sections: Vec<TBox>,
    pub periods: Vec<PeriodLayout>,
    pub connectors: Vec<Connector>,
    pub axis: Line,
    pub title: Option<Placed>,
    pub bounds: Rect,
}

/// `scaleColors`.
pub(super) fn scale_colors(ctx: &RenderContext<'_>) -> bool {
    ctx.theme.value("timelineScaleColors") == "true"
}

/// `theme.gradient() !== undefined`.
pub(super) fn gradient_on(ctx: &RenderContext<'_>) -> bool {
    ctx.theme.gradient().is_some()
}

/// `BoxStrokes`: (outline, rule).
pub(super) fn box_strokes(ctx: &RenderContext<'_>) -> (f64, f64) {
    if !scale_colors(ctx) {
        return (ctx.theme.number("strokeWidth"), 0.0);
    }
    if gradient_on(ctx) {
        (GRADIENT_WIDTH, GRADIENT_WIDTH)
    } else {
        (0.0, RULE_WIDTH)
    }
}

/// `fontWeightOf`.
pub(super) fn weight_of(value: &str, bold: f64, normal: f64) -> f64 {
    if value == "bold" || value == "bolder" {
        return bold;
    }
    let n = string_number(value);
    if n.is_finite() && n > 0.0 {
        n
    } else {
        normal
    }
}

struct Env<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    font_size: f64,
    left_margin: f64,
    padding: f64,
    multicolor: bool,
    axis_width: f64,
    connector_width: f64,
    strokes: (f64, f64),
    font: FontKey,
    title_font: FontKey,
    title_ref_font: FontKey,
    always: bool,
}

impl Env<'_, '_> {
    fn measure(&self, text: &str, wrap: f64, font: Option<&FontKey>) -> MeasuredLabel {
        let source = label_source(text, false, self.always);
        layout_label(
            &source.text,
            font.unwrap_or(&self.font),
            wrap.max(MIN_WRAP),
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                keep_words: true,
                inline: Some(&self.ctx.inline),
                ..LabelOptions::default()
            },
        )
    }

    fn box_height(&self, label: &MeasuredLabel, padding: f64) -> f64 {
        label.height + self.font_size * HEIGHT_EM + padding
    }

    /// `slotOf`.
    fn slot_of(&self, model: &TimelineModel, p: &TimelinePeriod, index: usize) -> usize {
        if !model.sections.is_empty() {
            return p.section.unwrap_or(0);
        }
        if self.multicolor {
            index
        } else {
            0
        }
    }

    /// `line`, with `arrowAt`.
    fn line(&self, x1: f64, y1: f64, x2: f64, y2: f64, width: f64) -> Line {
        let len = jsmath::hypot(x2 - x1, y2 - y1);
        let (dx, dy) = if len > 0.0 {
            ((x2 - x1) / len, (y2 - y1) / len)
        } else {
            (1.0, 0.0)
        };
        let at = |along: f64, across: f64| Point {
            x: x2 + dx * along * width - dy * across * width,
            y: y2 + dy * along * width + dx * across * width,
        };
        Line {
            x1,
            y1,
            x2,
            y2,
            width,
            arrow: Arrowhead {
                tip: at(ARROW_AHEAD, 0.0),
                left: at(-ARROW_BACK, -ARROW_HALF),
                right: at(-ARROW_BACK, ARROW_HALF),
            },
        }
    }
}

fn length_of(v: Option<&Value>, fallback: f64) -> f64 {
    match v {
        Some(Value::Num(n)) if n.is_finite() && *n >= 0.0 => *n,
        _ => fallback,
    }
}

fn env_of<'a, 'c>(ctx: &'a RenderContext<'c>) -> Env<'a, 'c> {
    let th = &ctx.theme;
    let font_size = th.number("fontSize");
    let family = th.value("fontFamily");
    let font = FontKey {
        family: family.clone(),
        size: font_size,
        weight: weight_of(&th.value("fontWeight"), WEIGHT_BOLD, WEIGHT_NORMAL),
    };
    let four_ex = Value::Str(TITLE_FONT_SIZE.into());
    let title_size = font_size_px(Some(&four_ex), font_size).unwrap_or(font_size);
    let ref_size = font_size_px(Some(&four_ex), TITLE_REFERENCE_FONT_SIZE).unwrap_or(32.0);
    let stroke = (!scale_colors(ctx)).then(|| th.number("strokeWidth"));
    Env {
        ctx,
        font_size: length_of(ctx.config.at("fontSize"), FONT_SIZE),
        left_margin: length_of(ctx.config.at("timeline.leftMargin"), LEFT_MARGIN),
        padding: length_of(ctx.config.at("timeline.padding"), PADDING),
        multicolor: !matches!(
            ctx.config.at("timeline.disableMulticolor"),
            Some(Value::Bool(true))
        ),
        axis_width: stroke.unwrap_or(AXIS_WIDTH),
        connector_width: stroke.unwrap_or(CONNECTOR_WIDTH),
        strokes: box_strokes(ctx),
        font,
        title_font: FontKey {
            family: family.clone(),
            size: title_size,
            weight: TITLE_FONT_WEIGHT,
        },
        title_ref_font: FontKey {
            family,
            size: ref_size,
            weight: TITLE_FONT_WEIGHT,
        },
        always: matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true))),
    }
}

/// `Bounds`: a [`RectUnion`] of points.
#[derive(Clone, Copy)]
struct Bounds(RectUnion);

impl Bounds {
    fn new() -> Self {
        Bounds(RectUnion::new())
    }

    fn point(&mut self, x: f64, y: f64) -> &mut Self {
        self.0.add(&Rect::new(x, y, 0.0, 0.0));
        self
    }

    fn add(&mut self, r: &Rect) -> &mut Self {
        self.point(r.x, r.y).point(r.x + r.width, r.y + r.height)
    }

    fn segment(&mut self, l: &Line) -> &mut Self {
        self.point(l.x1, l.y1).point(l.x2, l.y2)
    }

    fn stroke(&mut self, l: &Line) -> &mut Self {
        let half = l.width / 2.0;
        for (x, y) in [(l.x1, l.y1), (l.x2, l.y2)] {
            self.point(x - half, y - half).point(x + half, y + half);
        }
        for p in [&l.arrow.tip, &l.arrow.left, &l.arrow.right] {
            self.point(p.x, p.y);
        }
        self
    }

    fn rect(&self) -> Rect {
        self.0.rect()
    }

    /// `box(origin)`.
    fn boxed(&self, ox: f64, oy: f64) -> Rect {
        let r = self.rect();
        if r.width < 0.0 {
            Rect::new(ox, oy, 0.0, 0.0)
        } else {
            r
        }
    }
}

/// `Group`.
pub(super) struct Group {
    pub section: Option<usize>,
    pub periods: Vec<usize>,
}

/// `groupsOf`.
pub(super) fn groups_of(model: &TimelineModel) -> Vec<Group> {
    let mut by: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    for (i, p) in model.periods.iter().enumerate() {
        by.entry(p.section).or_default().push(i);
    }
    let mut out = Vec::new();
    if let Some(lead) = by.remove(&None) {
        out.push(Group {
            section: None,
            periods: lead,
        });
    }
    for s in 0..model.sections.len() {
        out.push(Group {
            section: Some(s),
            periods: by.remove(&Some(s)).unwrap_or_default(),
        });
    }
    out
}

/// `overflow`.
fn overflow(label: &MeasuredLabel, wrap: f64) -> f64 {
    (label.width - wrap).max(0.0)
}

/// `TitleBlock`.
struct TitleBlock {
    label: Option<MeasuredLabel>,
    shift: f64,
}

fn title_block(env: &Env<'_, '_>, title: Option<&str>) -> TitleBlock {
    let Some(title) = title.filter(|t| !crate::v13::core::svg::style::js_trim(t).is_empty()) else {
        return TitleBlock {
            label: None,
            shift: 0.0,
        };
    };
    let label = env.measure(title, f64::INFINITY, Some(&env.title_font));
    let r = env.measure(title, f64::INFINITY, Some(&env.title_ref_font));
    let ref_bottom = -r.baseline + r.line_height;
    let bottom = -label.baseline + label.height;
    TitleBlock {
        shift: (bottom - ref_bottom).max(0.0),
        label: Some(label),
    }
}

/// `placeTitle`: the content's bounds, their box and the title.
fn place_title(
    env: &Env<'_, '_>,
    heading: TitleBlock,
    sections: &[TBox],
    periods: &[PeriodLayout],
    connectors: &[Connector],
    origin: Point,
) -> (Bounds, Rect, Option<Placed>) {
    let mut content = Bounds::new();
    for s in sections {
        content.add(&s.rect());
    }
    for p in periods {
        content.add(&p.b.rect());
        for e in &p.events {
            content.add(&e.rect());
        }
    }
    for c in connectors {
        content.segment(&c.line);
    }
    let b = content.boxed(origin.x, origin.y);
    let title = heading.label.map(|text| Placed {
        x: b.width / 2.0 - env.left_margin,
        y: TITLE_BASELINE - text.baseline,
        width: text.width,
        height: text.height,
        text,
    });
    (content, b, title)
}

/// `finish`.
fn finish(
    env: &Env<'_, '_>,
    td: bool,
    sections: Vec<TBox>,
    periods: Vec<PeriodLayout>,
    connectors: Vec<Connector>,
    axis: Line,
    title: Option<Placed>,
) -> TimelineLayout {
    let mut v12 = Bounds::new();
    let mut drawn = Bounds::new();
    let (outline, rule) = env.strokes;
    let mut boxed = |r: Rect| {
        v12.add(&r);
        let o = outline / 2.0;
        drawn.add(&Rect::new(
            r.x - o,
            r.y - o,
            r.width + outline,
            r.height + outline,
        ));
        drawn.point(r.x, r.y + r.height + rule / 2.0);
    };
    for s in &sections {
        boxed(s.rect());
    }
    for p in &periods {
        boxed(p.b.rect());
        for e in &p.events {
            boxed(e.rect());
        }
    }
    for l in connectors
        .iter()
        .map(|c| &c.line)
        .chain(std::iter::once(&axis))
    {
        v12.segment(l);
        drawn.stroke(l);
    }
    if let Some(t) = &title {
        v12.add(&Rect::new(t.x, t.y, t.width, t.height));
    }
    let inner = v12.boxed(0.0, 0.0);
    let pad = env.padding;
    drawn.add(&Rect::new(
        inner.x - pad,
        inner.y - pad,
        inner.width + 2.0 * pad,
        inner.height + 2.0 * pad,
    ));
    TimelineLayout {
        td,
        sections,
        periods,
        connectors,
        axis,
        title,
        bounds: drawn.boxed(0.0, 0.0),
    }
}

/// `layoutTimeline`.
pub(super) fn layout(model: &TimelineModel, ctx: &RenderContext<'_>) -> TimelineLayout {
    let env = env_of(ctx);
    if model.td {
        layout_td(&env, model)
    } else {
        layout_lr(&env, model)
    }
}

/// A section box of the LR layout.
struct SectionBox {
    s: usize,
    x: f64,
    span: f64,
    label: MeasuredLabel,
}

fn layout_lr(env: &Env<'_, '_>, model: &TimelineModel) -> TimelineLayout {
    let box_width = LR_WRAP + 2.0 * LR_PADDING;
    let left = ORIGIN_X + env.left_margin;
    let heading = title_block(env, model.title.as_deref());
    let top = ORIGIN_Y + heading.shift;
    let groups = groups_of(model);

    let period_labels: Vec<MeasuredLabel> = model
        .periods
        .iter()
        .map(|p| env.measure(&p.text, LR_WRAP, None))
        .collect();
    let event_labels: Vec<Vec<MeasuredLabel>> = model
        .periods
        .iter()
        .map(|p| {
            p.events
                .iter()
                .map(|e| env.measure(&e.text, LR_WRAP, None))
                .collect()
        })
        .collect();
    let mut task_height: f64 = 0.0;
    for label in &period_labels {
        task_height = task_height.max(env.box_height(label, LR_PADDING) + LR_FLOOR_EXTRA);
    }
    let mut section_floor: f64 = 0.0;
    for s in &model.sections {
        let label = env.measure(&s.text, LR_WRAP, None);
        section_floor = section_floor.max(env.box_height(&label, LR_PADDING) + LR_FLOOR_EXTRA);
    }
    let mut stack_length: f64 = 0.0;
    for labels in &event_labels {
        let mut sum = 0.0;
        for label in labels {
            sum += env.box_height(label, LR_PADDING);
        }
        if !labels.is_empty() {
            sum += (labels.len() - 1) as f64 * LR_EVENT_GAP;
        }
        stack_length = stack_length.max(sum);
    }

    // `columnsOf`.
    let mut extra: Vec<f64> = (0..model.periods.len())
        .map(|i| {
            let mut w = overflow(&period_labels[i], LR_WRAP);
            for label in &event_labels[i] {
                w = w.max(overflow(label, LR_WRAP));
            }
            w
        })
        .collect();
    let mut empty_extra: HashMap<usize, f64> = HashMap::new();
    let mut section_text: HashMap<usize, MeasuredLabel> = HashMap::new();
    for g in &groups {
        let Some(s) = g.section else { continue };
        let columns = g.periods.len().max(1) as f64;
        let mut wrap = LR_PITCH * columns - LR_SECTION_TRIM;
        for &i in &g.periods {
            wrap += extra[i];
        }
        let label = env.measure(&model.sections[s].text, wrap, None);
        let share = overflow(&label, wrap) / columns;
        section_text.insert(s, label);
        if share == 0.0 {
            continue;
        }
        if g.periods.is_empty() {
            empty_extra.insert(s, share);
        }
        for &i in &g.periods {
            extra[i] += share;
        }
    }
    let mut section_boxes: Vec<SectionBox> = Vec::new();
    let mut column_x: Vec<f64> = vec![0.0; model.periods.len()];
    let mut x = left;
    for g in &groups {
        let start = x;
        if g.periods.is_empty() {
            x += LR_PITCH
                + g.section
                    .and_then(|s| empty_extra.get(&s))
                    .copied()
                    .unwrap_or(0.0);
        }
        for &i in &g.periods {
            column_x[i] = x;
            x += LR_PITCH + extra[i];
        }
        if let Some(s) = g.section {
            section_boxes.push(SectionBox {
                s,
                x: start,
                span: x - start,
                label: section_text
                    .remove(&s)
                    .unwrap_or_else(|| env.measure("", 1.0, None)),
            });
        }
    }

    let mut section_row: f64 = 0.0;
    let section_heights: Vec<f64> = section_boxes
        .iter()
        .map(|b| {
            let h = env.box_height(&b.label, LR_PADDING).max(section_floor);
            section_row = section_row.max(h);
            h
        })
        .collect();

    let period_top = if model.sections.is_empty() {
        top
    } else {
        top + section_row + LR_SECTION_GAP
    };
    let period_bottom = period_top + task_height;
    let axis_y = period_bottom + LR_AXIS_GAP;
    let events_top = (period_top + LR_EVENT_LEAD).max(axis_y + LR_EVENT_AXIS_GAP);
    let connector_end = period_bottom + (events_top - period_top) + stack_length;

    let mut periods: Vec<PeriodLayout> = Vec::new();
    let mut connectors: Vec<Connector> = Vec::new();
    let mut event_labels = event_labels;
    for (i, (p, plabel)) in model.periods.iter().zip(period_labels).enumerate() {
        let px = column_x[i];
        let width = box_width + extra[i];
        let slot = env.slot_of(model, p, i);
        let mut y = events_top;
        let labels = std::mem::take(&mut event_labels[i]);
        let events = p
            .events
            .iter()
            .zip(labels)
            .map(|(e, label)| {
                let height = env.box_height(&label, LR_PADDING).max(LR_EVENT_MIN_HEIGHT);
                let b = TBox {
                    ast: e.ast.clone(),
                    slot,
                    label,
                    padding: LR_PADDING,
                    x: px,
                    y,
                    width,
                    height,
                };
                y += height + LR_EVENT_GAP;
                b
            })
            .collect();
        periods.push(PeriodLayout {
            b: TBox {
                ast: p.ast.clone(),
                slot,
                label: plabel,
                padding: LR_PADDING,
                x: px,
                y: period_top,
                width,
                height: task_height,
            },
            events,
        });
        let cx = px + width / 2.0;
        connectors.push(Connector {
            line: env.line(cx, period_bottom, cx, connector_end, env.connector_width),
            period: i,
            event: None,
        });
    }

    let sections: Vec<TBox> = section_boxes
        .into_iter()
        .zip(section_heights)
        .map(|(b, height)| TBox {
            ast: model.sections[b.s].ast.clone(),
            slot: b.s,
            label: b.label,
            padding: LR_PADDING,
            x: b.x,
            y: top,
            width: b.span - LR_SECTION_TRIM + 2.0 * LR_PADDING,
            height,
        })
        .collect();

    let (_, b, title) = place_title(
        env,
        heading,
        &sections,
        &periods,
        &connectors,
        Point { x: left, y: top },
    );
    let axis_end = (b.width + LR_AXIS_END_MARGINS * env.left_margin).max(b.x + b.width);
    let axis = env.line(env.left_margin, axis_y, axis_end, axis_y, env.axis_width);
    finish(env, false, sections, periods, connectors, axis, title)
}

fn layout_td(env: &Env<'_, '_>, model: &TimelineModel) -> TimelineLayout {
    let pad2 = 2.0 * TD_PADDING;
    let period_width = TD_PERIOD_WRAP + pad2;
    let event_width = TD_EVENT_WRAP + pad2;
    let left = ORIGIN_X + env.left_margin;
    let heading = title_block(env, model.title.as_deref());
    let top = ORIGIN_Y + heading.shift;
    let left_width = period_width + TD_TASK_AXIS_GAP;
    let right_width = event_width + TD_EVENT_AXIS_GAP;
    let axis_x = left + left_width;
    let event_x = axis_x + TD_EVENT_AXIS_GAP;
    let section_wrap = TD_SECTION_MIN_WRAP.max(left_width + right_width - pad2);

    let mut period_labels: Vec<Option<MeasuredLabel>> = model
        .periods
        .iter()
        .map(|p| Some(env.measure(&p.text, TD_PERIOD_WRAP, None)))
        .collect();
    let mut event_labels: Vec<Vec<MeasuredLabel>> = model
        .periods
        .iter()
        .map(|p| {
            p.events
                .iter()
                .map(|e| env.measure(&e.text, TD_EVENT_WRAP, None))
                .collect()
        })
        .collect();
    let mut section_labels: Vec<Option<MeasuredLabel>> = model
        .sections
        .iter()
        .map(|s| Some(env.measure(&s.text, section_wrap, None)))
        .collect();
    let mut task_height: f64 = 0.0;
    for label in period_labels.iter().flatten() {
        task_height = task_height.max(env.box_height(label, TD_PADDING));
    }
    let mut section_height: f64 = 0.0;
    for label in section_labels.iter().flatten() {
        section_height = section_height.max(env.box_height(label, TD_PADDING));
    }
    let mut stack_height: f64 = 0.0;
    for labels in &event_labels {
        let mut sum = 0.0;
        for label in labels {
            sum += env.box_height(label, TD_PADDING);
        }
        if !labels.is_empty() {
            sum += (labels.len() - 1) as f64 * TD_EVENT_GAP;
        }
        stack_height = stack_height.max(sum);
    }
    let pitch = task_height.max(stack_height) + TD_ROW_GAP;

    let mut periods: Vec<Option<PeriodLayout>> = (0..model.periods.len()).map(|_| None).collect();
    let mut connectors: Vec<Connector> = Vec::new();
    let mut sections: Vec<TBox> = Vec::new();
    let mut y = top;
    for g in groups_of(model) {
        let mut band = Bounds::new();
        let mut rows_top = y;
        let mut header: Option<Rect> = None;
        let mut header_label = None;
        if let Some(s) = g.section {
            let label = section_labels[s]
                .take()
                .unwrap_or_else(|| env.measure("", 1.0, None));
            let height = env.box_height(&label, TD_PADDING).max(section_height);
            let width = section_wrap + overflow(&label, section_wrap) + pad2;
            let h = Rect::new(axis_x - left_width, y, width, height);
            band.add(&h);
            header = Some(h);
            header_label = Some(label);
            rows_top = y + height + TD_SECTION_TASK_GAP;
        }
        for (j, &i) in g.periods.iter().enumerate() {
            let p = &model.periods[i];
            let row_top = rows_top + j as f64 * pitch;
            let slot = env.slot_of(model, p, i);
            let mut ey = row_top;
            let labels = std::mem::take(&mut event_labels[i]);
            let mut events = Vec::with_capacity(labels.len());
            for (k, (e, label)) in p.events.iter().zip(labels).enumerate() {
                let height = env.box_height(&label, TD_PADDING);
                let b = TBox {
                    ast: e.ast.clone(),
                    slot,
                    padding: TD_PADDING,
                    x: event_x,
                    y: ey,
                    width: event_width + overflow(&label, TD_EVENT_WRAP),
                    height,
                    label,
                };
                let cy = ey + height / 2.0;
                connectors.push(Connector {
                    line: env.line(axis_x, cy, event_x, cy, env.connector_width),
                    period: i,
                    event: Some(k),
                });
                band.add(&b.rect());
                ey += height + TD_EVENT_GAP;
                events.push(b);
            }
            let plabel = period_labels[i]
                .take()
                .unwrap_or_else(|| env.measure("", 1.0, None));
            let width = period_width + overflow(&plabel, TD_PERIOD_WRAP);
            let period = PeriodLayout {
                b: TBox {
                    ast: p.ast.clone(),
                    slot,
                    label: plabel,
                    padding: TD_PADDING,
                    x: axis_x - TD_TASK_AXIS_GAP - width,
                    y: row_top,
                    width,
                    height: task_height,
                },
                events,
            };
            band.add(&period.b.rect());
            if let Some(h) = header {
                let x1 = h.x.min(period.b.x);
                let mut x2 = h.x + h.width;
                for e in &period.events {
                    x2 = x2.max(e.x + e.width);
                }
                header = Some(Rect::new(x1, h.y, x2 - x1, h.height));
            }
            periods[i] = Some(period);
        }
        let n = g.periods.len();
        let v12_next =
            rows_top + pitch * (n.max(1) as f64) - if n > 0 { 2.0 * TD_ROW_GAP } else { 0.0 };
        let held = band.boxed(left, y);
        y = v12_next.max(held.y + held.height + TD_ROW_GAP);
        if let (Some(h), Some(s), Some(label)) = (header, g.section, header_label) {
            sections.push(TBox {
                ast: model.sections[s].ast.clone(),
                slot: s,
                label,
                padding: TD_PADDING,
                x: h.x,
                y: h.y,
                width: h.width,
                height: h.height,
            });
        }
    }
    let periods: Vec<PeriodLayout> = periods.into_iter().flatten().collect();

    let (mut content, _, title) = place_title(
        env,
        heading,
        &sections,
        &periods,
        &connectors,
        Point { x: left, y: top },
    );
    if let Some(t) = &title {
        content.add(&Rect::new(t.x, t.y, t.width, t.height));
    }
    let all = content.boxed(left, top);
    let mut axis_top = top - TD_AXIS_TOP_EM * env.font_size;
    if let Some(t) = &title {
        if t.x < axis_x && t.x + t.width > axis_x {
            axis_top = axis_top.max(t.y + t.height);
        }
    }
    let axis = env.line(
        axis_x,
        axis_top,
        axis_x,
        all.y + all.height + TD_AXIS_BOTTOM_EM * env.font_size + TD_AXIS_BOTTOM_PAD,
        env.axis_width,
    );
    finish(env, true, sections, periods, connectors, axis, title)
}
