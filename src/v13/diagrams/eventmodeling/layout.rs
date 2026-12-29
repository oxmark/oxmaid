//! The event modeling custom layout: `src/layout/{layout,metrics,geometry,under,self-loop}.ts`
//! (the detours of `detour.ts` are in [`super::detour`]). Lanes stacked in index order, boxes
//! left to right with v12's stagger, relations along a lane, under a row, as a self loop under
//! a box, or between lanes. `layout: swimlane` (the #1426 prototype) is not ported: it lays out
//! as the default.

use super::detour::{detour_routes, FirstRoute};
use super::{expand_tabs, structure, EventModel, Kind, Relation, Structure};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::style::is_js_space;
use crate::v13::core::text::label::{
    layout_label, layout_literal_line, LabelOptions, MeasuredLabel, Run,
};
use crate::v13::core::text::measurer::style;
use crate::v13::core::text::{FontKey, InlineSpans, Measurer};
use crate::v13::diagrams::chart_kit::js_number_of;
use crate::v13::shared::layout::graph::clip_segment;
use crate::v13::shared::layout::{PlacedLabel, Rect, RectUnion};

/// `EVENTMODELING_METRICS`.
pub(crate) mod m {
    pub(crate) const LANE_MIN_HEIGHT: f64 = 70.0;
    pub(crate) const LANE_PADDING: f64 = 15.0;
    pub(crate) const LANE_GAP: f64 = 10.0;
    pub(crate) const BOX_PADDING: f64 = 10.0;
    pub(crate) const BOX_OVERLAP: f64 = 90.0;
    pub(crate) const BOX_MIN_WIDTH: f64 = 80.0;
    pub(crate) const BOX_MAX_WIDTH: f64 = 450.0;
    pub(crate) const BOX_MIN_HEIGHT: f64 = 80.0;
    pub(crate) const BOX_MAX_HEIGHT: f64 = 750.0;
    pub(crate) const CONTENT_START_X: f64 = 250.0;
    pub(crate) const TEXT_WRAP: f64 = 430.0;
    pub(crate) const BOX_TEXT_PADDING: f64 = 10.0;
    pub(crate) const LANE_LABEL_X: f64 = 30.0;
    pub(crate) const LANE_LABEL_Y: f64 = 30.0;
    pub(crate) const HEAD_LENGTH: f64 = 10.0;
    pub(crate) const HEAD_WIDTH: f64 = 7.0;
    pub(crate) const SELF_LOOP_DEPTH: f64 = 25.0;
    pub(crate) const SELF_LOOP_WIDTH: f64 = 20.0;
    pub(crate) const SELF_LOOP_INSET: f64 = 10.0;
    pub(crate) const UNDER_DROP: f64 = 25.0;
    pub(crate) const UNDER_STEP: f64 = 10.0;
    pub(crate) const RELATION_GAP: f64 = 5.0;
    pub(crate) const DETOUR_CLEARANCE: f64 = 10.0;
    pub(crate) const DETOUR_STEP: f64 = 8.0;
    pub(crate) const DETOUR_RUN_STEP: f64 = 3.0;
    pub(crate) const DETOUR_RUN_MARGIN: f64 = 2.0;
    pub(crate) const DETOUR_REACH: f64 = 100.0;
}

/// `SOURCE_ANCHOR` and `TARGET_ANCHOR`: shares of a box's width.
const SOURCE_ANCHOR: (f64, f64) = (2.0, 3.0);
const TARGET_ANCHOR: (f64, f64) = (1.0, 3.0);
/// `PADDING_HEADROOM`.
const PADDING_HEADROOM: f64 = 4.0;
/// `FONT_WEIGHT`.
pub(crate) const FONT_WEIGHT: f64 = 400.0;

/// `share`: `width` times a fraction, multiplied first.
fn share(width: f64, (n, d): (f64, f64)) -> f64 {
    (width * n) / d
}

/// `departure`.
fn departure(width: f64, k: usize, n: usize) -> f64 {
    if k == 0 {
        share(width, SOURCE_ANCHOR)
    } else {
        share(width, SOURCE_ANCHOR) + (share(width, TARGET_ANCHOR) * k as f64) / (n as f64 + 1.0)
    }
}

/// `departureBeforeLoop`.
fn departure_before_loop(width: f64, k: usize, n: usize) -> f64 {
    let leg = width - m::SELF_LOOP_INSET - m::SELF_LOOP_WIDTH;
    let two_thirds = share(width, SOURCE_ANCHOR);
    let last = if two_thirds < leg {
        two_thirds
    } else {
        leg - m::DETOUR_STEP
    };
    last - (share(width, TARGET_ANCHOR) * (n as f64 - 1.0 - k as f64)) / (n as f64 + 1.0)
}

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pt {
    pub x: f64,
    pub y: f64,
}

pub(crate) const fn pt(x: f64, y: f64) -> Pt {
    Pt { x, y }
}

/// `EventModelLaneLayout`.
pub(crate) struct LaneLayout {
    pub id: String,
    pub rect: Rect,
    pub label_at: Pt,
    pub label: PlacedLabel,
}

/// `EventModelBoxLayout`.
pub(crate) struct BoxLayout {
    pub ast: String,
    pub kind: Kind,
    pub lane: usize,
    pub rect: Rect,
    pub name: PlacedLabel,
    pub data: Option<PlacedLabel>,
}

/// `EventModelRoute`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    Down,
    Up,
    Along,
    Under,
    SelfLoop,
}

/// `EventModelRelationLayout`.
pub(crate) struct RelationLayout {
    pub source: usize,
    pub target: usize,
    pub id: String,
    pub ast: Option<String>,
    pub route: Route,
    pub points: Vec<Pt>,
    pub head: [Pt; 3],
}

/// `EventModelLayout`.
pub(crate) struct EventLayout {
    pub font: FontKey,
    pub radius: f64,
    pub lane_radius: f64,
    pub name_weight: Option<f64>,
    pub lane_font: FontKey,
    pub lane_spacing: f64,
    pub lanes: Vec<LaneLayout>,
    pub boxes: Vec<BoxLayout>,
    pub relations: Vec<RelationLayout>,
    pub bounds: Rect,
}

/// `Weighted`: a run style, or a font weight.
struct Weighted {
    style: u32,
    weight: f64,
}

/// `weighted`.
fn weighted(value: &str) -> Weighted {
    if value == "bold" {
        return Weighted {
            style: style::BOLD,
            weight: FONT_WEIGHT,
        };
    }
    let n = js_number_of(value);
    Weighted {
        style: 0,
        weight: if n.is_finite() { n } else { FONT_WEIGHT },
    }
}

/// `Env`: the label and width measurements of one layout.
struct Env<'a> {
    measurer: &'a Measurer,
    inline: InlineSpans,
    font: FontKey,
    name_font: FontKey,
    name_style: u32,
    lane_font: FontKey,
    lane_style: u32,
    lane_spacing: f64,
    /// The data is laid out as written: ASCII has no no-break space.
    literal_data: bool,
}

impl Env<'_> {
    fn label(&self, text: &str, wrap: f64, key: &FontKey, style: u32) -> MeasuredLabel {
        layout_label(
            text,
            key,
            wrap,
            self.measurer,
            LabelOptions {
                style,
                inline: Some(&self.inline),
                ..Default::default()
            },
        )
    }

    fn data(&self, text: &str, wrap: f64) -> MeasuredLabel {
        if self.literal_data {
            return layout_literal_line(text, &self.font, wrap, self.measurer, style::MONO);
        }
        self.label(&literal(text), wrap, &self.font, style::MONO)
    }

    fn name(&self, text: &str, wrap: f64) -> MeasuredLabel {
        self.label(text, wrap, &self.name_font, self.name_style)
    }

    fn lane_label(&self, text: &str) -> MeasuredLabel {
        let label = self.label(text, f64::INFINITY, &self.lane_font, self.lane_style);
        spaced(label, self.lane_spacing)
    }

    fn mono_width(&self, text: &str) -> f64 {
        self.measurer.width(text, &self.font, style::MONO)
    }
}

/// `spaced`: `label` with `spacing` after each character in its widths.
fn spaced(mut label: MeasuredLabel, spacing: f64) -> MeasuredLabel {
    if spacing == 0.0 {
        return label;
    }
    let mut width = 0.0;
    for (k, w) in label.widths.iter_mut().enumerate() {
        let chars: usize = label
            .lines
            .get(k)
            .map_or(0, |l| l.iter().map(|r| r.text.chars().count()).sum());
        *w += spacing * chars as f64;
        width = js_max(width, *w);
    }
    label.width = width;
    label
}

/// `literal`: `&`, `<` and `\` as character references, blanks as no-break spaces.
fn literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '\\' => out.push_str("&#92;"),
            ' ' | '\t' => out.push('\u{a0}'),
            c => out.push(c),
        }
    }
    out
}

/// `BoxText`.
struct BoxText {
    name: MeasuredLabel,
    data: Option<MeasuredLabel>,
    gap: f64,
    width: f64,
    height: f64,
}

/// `measured`.
fn measured(
    lines: Vec<Vec<Run>>,
    indents: Vec<f64>,
    widths: Vec<f64>,
    line_height: f64,
    baseline: f64,
    left: bool,
) -> MeasuredLabel {
    let mut width = 0.0;
    for &w in &widths {
        width = js_max(width, w);
    }
    MeasuredLabel {
        height: lines.len() as f64 * line_height,
        lines,
        indents,
        widths,
        width,
        line_height,
        baseline,
        left,
        baselines: None,
    }
}

/// `upTo`: `label` with only the lines that fit in `room`.
fn up_to(label: MeasuredLabel, room: f64) -> MeasuredLabel {
    if label.height <= room {
        return label;
    }
    let n = if label.line_height > 0.0 {
        js_max(0.0, (room / label.line_height).floor()) as usize
    } else {
        0
    };
    let n = n.min(label.lines.len());
    let mut lines = label.lines;
    lines.truncate(n);
    let mut indents = label.indents;
    indents.truncate(n);
    let mut widths = label.widths;
    widths.truncate(n);
    measured(
        lines,
        indents,
        widths,
        label.line_height,
        label.baseline,
        label.left,
    )
}

/// `dataLabel`: each source line laid out on its own, as written, indents kept.
fn data_label(env: &Env<'_>, text: &str) -> MeasuredLabel {
    let mut lines = Vec::new();
    let mut indents = Vec::new();
    let mut widths = Vec::new();
    let mut line_height = 0.0;
    let mut baseline = 0.0;
    for written in text.split('\n') {
        let source = expand_tabs(written);
        let body = source.trim_start_matches(is_js_space);
        let lead = &source[..source.len() - body.len()];
        let indent = if lead.is_empty() {
            0.0
        } else {
            js_min(env.mono_width(lead), m::TEXT_WRAP / 2.0)
        };
        let label = env.data(body, m::TEXT_WRAP - indent);
        line_height = label.line_height;
        baseline = label.baseline;
        if label.lines.is_empty() {
            lines.push(Vec::new());
            indents.push(0.0);
            widths.push(0.0);
            continue;
        }
        for (i, line) in label.lines.into_iter().enumerate() {
            lines.push(line);
            indents.push(indent + label.indents.get(i).copied().unwrap_or(0.0));
            widths.push(indent + label.widths.get(i).copied().unwrap_or(0.0));
        }
    }
    measured(lines, indents, widths, line_height, baseline, true)
}

/// `boxText`: the name and the data, lines past the greatest box left out.
fn box_text(env: &Env<'_>, name: &str, data: Option<&str>) -> BoxText {
    let room = m::BOX_MAX_HEIGHT - 2.0 * m::BOX_TEXT_PADDING;
    let full_name = env.name(name, m::TEXT_WRAP);
    let full_name_lines = full_name.lines.len();
    let name_label = up_to(full_name, room);
    let gap = name_label.line_height;
    let full_data = data.filter(|d| !d.is_empty()).map(|d| data_label(env, d));
    let full_data_lines = full_data.as_ref().map(|d| d.lines.len());
    let fit = full_data.map(|d| up_to(d, room - name_label.height - gap));
    let shown = fit.filter(|d| !d.lines.is_empty());
    let clipped = name_label.lines.len() < full_name_lines
        || full_data_lines.is_some_and(|n| shown.as_ref().map_or(0, |d| d.lines.len()) < n);
    let width = js_max(name_label.width, shown.as_ref().map_or(0.0, |d| d.width));
    let height = if clipped {
        room
    } else {
        name_label.height + shown.as_ref().map_or(0.0, |d| gap + d.height)
    };
    BoxText {
        name: name_label,
        data: shown,
        gap,
        width,
        height,
    }
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    js_max(lo, js_min(hi, v))
}

fn placed(text: MeasuredLabel, x: f64, y: f64) -> PlacedLabel {
    PlacedLabel {
        x,
        y,
        width: text.width,
        height: text.height,
        text,
    }
}

/// `eventModelingConfig(...).padding`: a number, or a numeric string, of 0 or more that keeps
/// the bounds finite; else 30.
fn padding_of(config: &crate::v13::core::config::Map) -> f64 {
    let fallback = 30.0;
    let n = match config.at("eventmodeling.padding") {
        None => return fallback,
        Some(Value::Num(n)) => *n,
        Some(Value::Str(s)) if !crate::v13::core::svg::style::js_trim(s).is_empty() => {
            js_number_of(s)
        }
        Some(_) => f64::NAN,
    };
    if n >= 0.0 && (n * PADDING_HEADROOM).is_finite() {
        n
    } else {
        fallback
    }
}

/// A sized box before its lane is known: the box layout's fields but `y`, `name` and `data`.
struct Sized {
    ast: String,
    kind: Kind,
    lane: usize,
    x: f64,
    width: f64,
    height: f64,
}

/// `layoutEventModel`.
pub(crate) fn layout(model: &EventModel, ctx: &RenderContext<'_>) -> EventLayout {
    let theme = &ctx.theme;
    let font = FontKey {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: FONT_WEIGHT,
    };
    let name = weighted(&theme.value("emNameFontWeight"));
    let lane = weighted(&theme.value("emSwimlaneLabelFontWeight"));
    let lane_font = FontKey {
        family: font.family.clone(),
        size: theme.number("emSwimlaneLabelFontSize"),
        weight: lane.weight,
    };
    let lane_spacing = theme.number("emSwimlaneLabelLetterSpacing");
    let env = Env {
        measurer: &ctx.measurer,
        inline: ctx.inline.tags_only(),
        name_font: FontKey {
            weight: name.weight,
            ..font.clone()
        },
        name_style: name.style,
        lane_font: lane_font.clone(),
        lane_style: lane.style,
        lane_spacing,
        literal_data: ctx.units.cells && ctx.ascii.ascii,
        font: font.clone(),
    };
    let padding = padding_of(ctx.config);
    let st = structure(model);
    let Structure {
        lanes: lane_list,
        boxes: box_list,
        relations,
    } = &st;

    // `sizeBoxes`.
    let mut lane_right: Vec<Option<f64>> = vec![None; lane_list.len()];
    let mut lane_tallest: Vec<f64> = vec![0.0; lane_list.len()];
    let mut sized: Vec<Sized> = Vec::with_capacity(box_list.len());
    let mut texts: Vec<BoxText> = Vec::with_capacity(box_list.len());
    let mut previous: Option<(f64, f64)> = None;
    for b in box_list {
        let frame = &model.frames[b.frame];
        let text = box_text(&env, &b.name, b.data.as_deref());
        let width = clamp(
            text.width + 2.0 * m::BOX_TEXT_PADDING,
            m::BOX_MIN_WIDTH,
            m::BOX_MAX_WIDTH,
        );
        let height = clamp(
            text.height + 2.0 * m::BOX_TEXT_PADDING,
            m::BOX_MIN_HEIGHT,
            m::BOX_MAX_HEIGHT,
        );
        let w = width + 2.0 * m::BOX_PADDING;
        let h = height + 2.0 * m::BOX_PADDING;
        let right = lane_right[b.lane];
        let mut x = m::CONTENT_START_X;
        if let Some((px, pw)) = previous {
            let stagger = px + pw + 2.0 * m::BOX_PADDING - m::BOX_OVERLAP;
            x = match right {
                None => stagger,
                Some(r) => js_max(stagger, r + m::BOX_PADDING),
            };
        }
        lane_right[b.lane] = Some(x + w);
        lane_tallest[b.lane] = js_max(lane_tallest[b.lane], h);
        previous = Some((x, w));
        texts.push(text);
        sized.push(Sized {
            ast: frame.ast.clone(),
            kind: frame.kind,
            lane: b.lane,
            x,
            width: w,
            height: h,
        });
    }
    let mut max_r: f64 = 0.0;
    for b in &sized {
        max_r = js_max(max_r, b.x + b.width + m::BOX_PADDING);
    }

    let under = plan_under(relations, &sized, lane_list.len());

    let mut lanes: Vec<LaneLayout> = Vec::with_capacity(lane_list.len());
    let mut y = 0.0;
    for (k, l) in lane_list.iter().enumerate() {
        let fit = js_max(m::LANE_MIN_HEIGHT, lane_tallest[k]) + 2.0 * m::LANE_PADDING;
        let height = js_max(fit, under.depth[k] + m::LANE_PADDING);
        let text = env.lane_label(&l.label);
        let label_at = pt(m::LANE_LABEL_X, y + m::LANE_LABEL_Y);
        let baseline = text.baseline;
        lanes.push(LaneLayout {
            id: format!("lane:{}", l.index),
            rect: Rect::new(0.0, y, max_r + m::LANE_PADDING, height),
            label_at,
            label: placed(text, label_at.x, label_at.y - baseline),
        });
        y += height + m::LANE_GAP;
    }

    let boxes: Vec<BoxLayout> = sized
        .into_iter()
        .zip(texts)
        .map(|(b, text)| {
            let top = lanes[b.lane].rect.y + m::LANE_PADDING;
            let rect = Rect::new(b.x, top, b.width, b.height);
            let (name, data) = place_text(text, rect);
            BoxLayout {
                ast: b.ast,
                kind: b.kind,
                lane: b.lane,
                rect,
                name,
                data,
            }
        })
        .collect();

    let mut under_boxes = vec![false; boxes.len()];
    for (k, _) in under.routes.iter().enumerate().filter(|(_, u)| u.is_some()) {
        under_boxes[relations[k].source] = true;
        under_boxes[relations[k].target] = true;
    }
    let plan = plan_departures(relations, &boxes, &lanes, &under_boxes);
    let first: Vec<FirstRoute> = relations
        .iter()
        .enumerate()
        .map(|(k, r)| {
            let below = under.routes[k];
            let leaves = plan.departures[k];
            let legs = plan.loops[r.source];
            relation_route(r, &boxes, &lanes, below, leaves, legs)
        })
        .collect();
    let lines = detour_routes(&first, &boxes, &lanes);
    let relations: Vec<RelationLayout> = relations
        .iter()
        .zip(first)
        .zip(lines)
        .map(|((r, f), points)| RelationLayout {
            source: r.source,
            target: r.target,
            id: r.id.clone(),
            ast: r.ast.clone(),
            route: f.route,
            head: head_of(&points),
            points,
        })
        .collect();

    // `drawn`, then the union grown by the padding.
    let mut u = RectUnion::new();
    for l in &lanes {
        u.add(&l.rect);
        u.add(&l.label.rect());
    }
    for b in &boxes {
        u.add(&b.rect);
        u.add(&b.name.rect());
        if let Some(d) = &b.data {
            u.add(&d.rect());
        }
    }
    for r in &relations {
        for p in r.points.iter().chain(r.head.iter()) {
            u.add(&Rect::new(p.x, p.y, 0.0, 0.0));
        }
    }
    let union = if lanes.is_empty() && boxes.is_empty() && relations.is_empty() {
        Rect::default()
    } else {
        u.rect()
    };
    let bounds = Rect::new(
        union.x - padding,
        union.y - padding,
        union.width + 2.0 * padding,
        union.height + 2.0 * padding,
    );
    EventLayout {
        font,
        radius: theme.number("emBoxRadius"),
        lane_radius: theme.number("emSwimlaneRadius"),
        name_weight: (name.weight != FONT_WEIGHT).then_some(name.weight),
        lane_font,
        lane_spacing,
        lanes,
        boxes,
        relations,
        bounds,
    }
}

/// `placeText`: the name centred in the box, the data from the text area's left edge.
fn place_text(text: BoxText, r: Rect) -> (PlacedLabel, Option<PlacedLabel>) {
    let inset = m::BOX_PADDING + m::BOX_TEXT_PADDING;
    let top = r.y + (r.height - text.height) / 2.0;
    let name_height = text.name.height;
    let name_x = r.x + (r.width - text.name.width) / 2.0;
    let name = placed(text.name, name_x, top);
    let data = text
        .data
        .map(|d| placed(d, r.x + inset, top + name_height + text.gap));
    (name, data)
}

/// `relationOf` (without the head, which follows the detour).
fn relation_route(
    r: &Relation,
    boxes: &[BoxLayout],
    lanes: &[LaneLayout],
    below: Option<UnderRoute>,
    leaves: Option<f64>,
    legs: Option<(f64, f64)>,
) -> FirstRoute {
    let s = &boxes[r.source].rect;
    let t = &boxes[r.target].rect;
    let lane_top = lanes[boxes[r.source].lane].rect.y;
    let (route, points) = if r.source == r.target {
        let (from, end) = legs.unwrap_or((s.x, s.x));
        (
            Route::SelfLoop,
            under_row(s, s, from, end, s.y + s.height + m::SELF_LOOP_DEPTH),
        )
    } else if let Some(b) = below {
        (
            Route::Under,
            under_row(s, t, b.from, b.to, lane_top + b.depth),
        )
    } else {
        match upward(r, boxes, lanes) {
            None => (
                Route::Along,
                vec![
                    pt(s.x + s.width, s.y + s.height / 2.0),
                    pt(t.x, t.y + t.height / 2.0),
                ],
            ),
            Some(up) => (
                if up { Route::Up } else { Route::Down },
                vec![
                    pt(
                        leaves.unwrap_or(s.x + share(s.width, SOURCE_ANCHOR)),
                        if up { s.y } else { s.y + s.height },
                    ),
                    pt(
                        t.x + share(t.width, TARGET_ANCHOR),
                        if up { t.y + t.height } else { t.y },
                    ),
                ],
            ),
        }
    };
    FirstRoute {
        source: r.source,
        target: r.target,
        route,
        points,
    }
}

/// `underRow`.
fn under_row(s: &Rect, t: &Rect, from: f64, to: f64, channel: f64) -> Vec<Pt> {
    vec![
        pt(from, s.y + s.height),
        pt(from, channel),
        pt(to, channel),
        pt(to, t.y + t.height),
    ]
}

/// `headAt`: base corner, tip, base corner.
pub(crate) fn head_at(tip: Pt, ux: f64, uy: f64) -> [Pt; 3] {
    let bx = tip.x - ux * m::HEAD_LENGTH;
    let by = tip.y - uy * m::HEAD_LENGTH;
    let half = m::HEAD_WIDTH / 2.0;
    [
        pt(bx - uy * half, by + ux * half),
        tip,
        pt(bx + uy * half, by - ux * half),
    ]
}

/// `headOf`: the head along the last segment.
fn head_of(points: &[Pt]) -> [Pt; 3] {
    let tip = points.last().copied().unwrap_or(pt(0.0, 0.0));
    let from = if points.len() >= 2 {
        points[points.len() - 2]
    } else {
        tip
    };
    let dx = tip.x - from.x;
    let dy = tip.y - from.y;
    let length = crate::fdlibm::hypot(dx, dy);
    if length > 0.0 {
        head_at(tip, dx / length, dy / length)
    } else {
        head_at(tip, 0.0, 1.0)
    }
}

/// `upward`: whether a relation between lanes runs up; `None` within a lane.
pub(crate) fn upward(r: &Relation, boxes: &[BoxLayout], lanes: &[LaneLayout]) -> Option<bool> {
    let s = &boxes[r.source];
    let t = &boxes[r.target];
    if s.lane == t.lane {
        return None;
    }
    Some(lanes[s.lane].rect.y > lanes[t.lane].rect.y)
}

/// `segmentMeets`: the segment meets the closed box.
pub(crate) fn segment_meets(p: Pt, q: Pt, r: &Rect) -> bool {
    clip_segment(
        (p.x, p.y),
        (q.x - p.x, q.y - p.y),
        (r.x, r.y, r.x + r.width, r.y + r.height),
    )
    .is_some()
}

// ---- under.ts ----

/// `UnderRoute`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UnderRoute {
    from: f64,
    to: f64,
    depth: f64,
}

/// `UnderPlan`: by relation, its route under the row; by lane, the depth below its top.
struct UnderPlan {
    routes: Vec<Option<UnderRoute>>,
    depth: Vec<f64>,
}

struct Arc {
    index: usize,
    lane: usize,
    a: usize,
    b: usize,
    forward: bool,
    depth: f64,
    left: f64,
    right: f64,
}

fn bottom_of(b: &Sized) -> f64 {
    m::LANE_PADDING + b.height
}

/// `planUnder`.
fn plan_under(relations: &[Relation], boxes: &[Sized], lane_count: usize) -> UnderPlan {
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); lane_count];
    let mut place: Vec<usize> = Vec::with_capacity(boxes.len());
    for (k, b) in boxes.iter().enumerate() {
        place.push(rows[b.lane].len());
        rows[b.lane].push(k);
    }
    let mut depth = vec![0.0; lane_count];
    let mut looped = vec![false; boxes.len()];
    for r in relations {
        if r.source != r.target {
            continue;
        }
        let b = &boxes[r.source];
        looped[r.source] = true;
        depth[b.lane] = js_max(depth[b.lane], bottom_of(b) + m::SELF_LOOP_DEPTH);
    }
    // `arcsOf`.
    let mut arcs: Vec<Arc> = Vec::new();
    for (index, r) in relations.iter().enumerate() {
        let (s, t) = (&boxes[r.source], &boxes[r.target]);
        if s.lane != t.lane {
            continue;
        }
        let from = place[r.source];
        let to = place[r.target];
        let (a, b) = (from.min(to), from.max(to));
        if b - a > 1 {
            arcs.push(Arc {
                index,
                lane: s.lane,
                a,
                b,
                forward: from < to,
                depth: 0.0,
                left: 0.0,
                right: 0.0,
            });
        }
    }
    arcs.sort_by(|p, q| (p.b - p.a).cmp(&(q.b - q.a)).then(p.a.cmp(&q.a)));
    let mut taken: Vec<Vec<f64>> = rows.iter().map(|r| vec![0.0; r.len()]).collect();
    for arc in &mut arcs {
        let row = &rows[arc.lane];
        let gaps = &mut taken[arc.lane];
        // `channel`.
        let mut y: f64 = 0.0;
        for &k in &row[arc.a..=arc.b] {
            let b = &boxes[k];
            y = js_max(y, bottom_of(b) + m::UNDER_DROP);
            if looped[k] {
                y = js_max(y, bottom_of(b) + m::SELF_LOOP_DEPTH + m::UNDER_STEP);
            }
        }
        for &g in &gaps[arc.a..arc.b] {
            if g > 0.0 {
                y = js_max(y, g + m::UNDER_STEP);
            }
        }
        for g in &mut gaps[arc.a..arc.b] {
            *g = js_max(*g, y);
        }
        arc.depth = y;
        depth[arc.lane] = js_max(depth[arc.lane], y);
    }
    // `spreadLegs`.
    let mut ends: Vec<(usize, Vec<(usize, bool)>)> = Vec::new();
    let mut slot_of: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut add = |k: usize, end: (usize, bool)| {
        let at = *slot_of.entry(k).or_insert_with(|| {
            ends.push((k, Vec::new()));
            ends.len() - 1
        });
        ends[at].1.push(end);
    };
    for (i, arc) in arcs.iter().enumerate() {
        let row = &rows[arc.lane];
        add(row[arc.a], (i, true));
        add(row[arc.b], (i, false));
    }
    for (k, list) in &mut ends {
        let rank = |&(i, right): &(usize, bool)| {
            if right {
                -arcs[i].depth
            } else {
                arcs[i].depth
            }
        };
        list.sort_by(|p, q| {
            (p.1 as u8).cmp(&(q.1 as u8)).then(
                rank(p)
                    .partial_cmp(&rank(q))
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
        });
        let b = &boxes[*k];
        let lo = share(b.width, TARGET_ANCHOR);
        let room = share(b.width, SOURCE_ANCHOR) - lo;
        let n = list.len() as f64;
        for (i, &(arc, right)) in list.iter().enumerate() {
            let x = b.x + lo + (room * (i as f64 + 1.0)) / (n + 1.0);
            if right {
                arcs[arc].left = x;
            } else {
                arcs[arc].right = x;
            }
        }
    }
    let mut routes: Vec<Option<UnderRoute>> = vec![None; relations.len()];
    for a in &arcs {
        routes[a.index] = Some(UnderRoute {
            from: if a.forward { a.left } else { a.right },
            to: if a.forward { a.right } else { a.left },
            depth: a.depth,
        });
    }
    UnderPlan { routes, depth }
}

// ---- self-loop.ts ----

/// `DeparturePlan`: by relation, where a relation between lanes leaves its source; by box, a
/// self loop's legs.
struct DeparturePlan {
    departures: Vec<Option<f64>>,
    loops: Vec<Option<(f64, f64)>>,
}

#[derive(Clone, Copy)]
struct Outgoing {
    k: usize,
    target_x: f64,
    target_y: f64,
}

/// `planDepartures`.
fn plan_departures(
    relations: &[Relation],
    boxes: &[BoxLayout],
    lanes: &[LaneLayout],
    under_boxes: &[bool],
) -> DeparturePlan {
    // `collectSides`.
    let mut tops: Vec<Vec<Outgoing>> = vec![Vec::new(); boxes.len()];
    let mut bottoms: Vec<Vec<Outgoing>> = vec![Vec::new(); boxes.len()];
    let mut looped: Vec<usize> = Vec::new();
    let mut is_looped = vec![false; boxes.len()];
    for (k, r) in relations.iter().enumerate() {
        if r.source == r.target {
            if !is_looped[r.source] {
                is_looped[r.source] = true;
                looped.push(r.source);
            }
            continue;
        }
        let Some(up) = upward(r, boxes, lanes) else {
            continue;
        };
        let t = &boxes[r.target].rect;
        let side = if up { &mut tops } else { &mut bottoms };
        side[r.source].push(Outgoing {
            k,
            target_x: t.x + share(t.width, TARGET_ANCHOR),
            target_y: if up { t.y + t.height } else { t.y },
        });
    }
    // `freeDepartures`.
    let mut departures: Vec<Option<f64>> = vec![None; relations.len()];
    let place = |b: usize, list: &[Outgoing], departures: &mut Vec<Option<f64>>| {
        let s = &boxes[b].rect;
        let ordered = sort_outgoing(list);
        for (i, o) in ordered.iter().enumerate() {
            departures[o.k] = Some(s.x + departure(s.width, i, ordered.len()));
        }
    };
    for (b, list) in tops.iter().enumerate() {
        place(b, list, &mut departures);
    }
    for (b, list) in bottoms.iter().enumerate() {
        if !is_looped[b] {
            place(b, list, &mut departures);
        }
    }
    // `collectArrivals`.
    let mut arrivals: Vec<Vec<Pt>> = vec![Vec::new(); boxes.len()];
    for (k, r) in relations.iter().enumerate() {
        if !is_looped[r.target] || upward(r, boxes, lanes) != Some(true) {
            continue;
        }
        let Some(from_x) = departures[k] else {
            continue;
        };
        arrivals[r.target].push(pt(from_x, boxes[r.source].rect.y));
    }
    let mut loops: Vec<Option<(f64, f64)>> = vec![None; boxes.len()];
    for b in looped {
        let s = &boxes[b].rect;
        let downs = sort_outgoing(&bottoms[b]);
        let (legs, placed) = choose_loop(s, &downs, &arrivals[b], under_boxes[b]);
        loops[b] = Some(legs);
        for (k, x) in placed {
            departures[k] = Some(x);
        }
    }
    DeparturePlan { departures, loops }
}

fn sort_outgoing(list: &[Outgoing]) -> Vec<Outgoing> {
    let mut out = list.to_vec();
    out.sort_by(|a, b| {
        a.target_x
            .partial_cmp(&b.target_x)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.k.cmp(&b.k))
    });
    out
}

#[derive(Clone, Copy)]
enum LoopSide {
    Right,
    Left,
    Center,
}

fn loop_legs(s: &Rect, side: LoopSide) -> (f64, f64) {
    match side {
        LoopSide::Right => {
            let to = s.x + s.width - m::SELF_LOOP_INSET;
            (to - m::SELF_LOOP_WIDTH, to)
        }
        LoopSide::Left => {
            let to = s.x + m::SELF_LOOP_INSET;
            (to + m::SELF_LOOP_WIDTH, to)
        }
        LoopSide::Center => {
            let from = s.x + (s.width - m::SELF_LOOP_WIDTH) / 2.0;
            (from, from + m::SELF_LOOP_WIDTH)
        }
    }
}

fn loop_rect(s: &Rect, (from, to): (f64, f64), pad: f64) -> Rect {
    let lo = js_min(from, to) - pad;
    let hi = js_max(from, to) + pad;
    Rect::new(lo, s.y + s.height, hi - lo, m::SELF_LOOP_DEPTH)
}

fn clears_downs(s: &Rect, legs: (f64, f64), downs: &[Outgoing], xs: &[f64]) -> bool {
    let r = loop_rect(s, legs, 0.0);
    let bottom = s.y + s.height;
    downs
        .iter()
        .zip(xs)
        .all(|(d, &x)| !segment_meets(pt(x, bottom), pt(d.target_x, d.target_y), &r))
}

fn clears_ups(s: &Rect, legs: (f64, f64), ups: &[Pt]) -> bool {
    let r = loop_rect(s, legs, m::HEAD_WIDTH / 2.0);
    let target = pt(s.x + share(s.width, TARGET_ANCHOR), s.y + s.height);
    ups.iter().all(|&u| !segment_meets(u, target, &r))
}

/// `chooseLoop`: the loop's legs and the bottom departures, by relation.
fn choose_loop(
    s: &Rect,
    downs: &[Outgoing],
    ups: &[Pt],
    has_under: bool,
) -> ((f64, f64), Vec<(usize, f64)>) {
    let n = downs.len();
    let right_legs = loop_legs(s, LoopSide::Right);
    let right_xs: Vec<f64> = (0..n)
        .map(|i| s.x + departure_before_loop(s.width, i, n))
        .collect();
    let with = |xs: Vec<f64>| downs.iter().map(|d| d.k).zip(xs).collect::<Vec<_>>();
    if clears_downs(s, right_legs, downs, &right_xs) {
        return (right_legs, with(right_xs));
    }
    let xs: Vec<f64> = (0..n).map(|i| s.x + departure(s.width, i, n)).collect();
    let left_legs = loop_legs(s, LoopSide::Left);
    if has_under || clears_ups(s, left_legs, ups) {
        return (left_legs, with(xs));
    }
    let center_legs = loop_legs(s, LoopSide::Center);
    let legs = if clears_ups(s, center_legs, ups) {
        center_legs
    } else {
        left_legs
    };
    (legs, with(xs))
}
