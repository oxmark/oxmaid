//! The sequence custom layout (`layoutKind: 'custom'`): `src/layout/layout.ts`, with
//! `env.ts`, `metrics.ts`, `bounds.ts`, `columns.ts` and `types.ts`. The first pass
//! (`geometry.ts`) is in [`geometry`], the second (`rows.ts`) in [`rows`].
//!
//! In character cells, for text output, halves are floored and labels stay clear of the box
//! borders.

mod geometry;
mod rows;

use std::collections::HashMap;

use super::{walk, Message, ParticipantKind, SeqBox, SequenceModel, Statement};
use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::js_round;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::js_number;
use crate::v13::core::svg::style::{check_font_family, js_trim};
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};

pub(crate) use rows::lifeline_offset;

// ---- helpers --------------------------------------------------------------------------

/// JavaScript's `Number(string)`.
pub(crate) fn js_to_number(s: &str) -> f64 {
    let t = js_trim(s);
    if t.is_empty() {
        return 0.0;
    }
    let (sign, body) = match t.as_bytes()[0] {
        b'+' => (1.0, &t[1..]),
        b'-' => (-1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    if sign == 1.0 && !t.starts_with('+') {
        let radix = match body.get(..2) {
            Some("0x" | "0X") => 16,
            Some("0o" | "0O") => 8,
            Some("0b" | "0B") => 2,
            _ => 0,
        };
        if radix != 0 {
            let digits = &body[2..];
            if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return digits.chars().fold(0.0, |acc, c| {
                acc * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
            });
        }
    }
    let b = body.as_bytes();
    let ok = !b.is_empty()
        && b.iter()
            .all(|&c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
        && (b[0].is_ascii_digit() || b[0] == b'.');
    if !ok {
        return f64::NAN;
    }
    body.parse::<f64>().map_or(f64::NAN, |v| sign * v)
}

/// `rawConfigNumber(value, true)` then `configNumber`'s range: finite, at least `min`, capped.
fn config_number(value: Option<&Value>, min: f64, max: f64) -> Option<f64> {
    let n = match value? {
        Value::Num(n) => *n,
        Value::Str(s) => js_to_number(s),
        _ => return None,
    };
    (n.is_finite() && n >= min).then(|| n.min(max))
}

/// `fontSizePx`: a checked `font-size` in px, resolved against `base`.
pub(crate) fn font_size_px(value: Option<&Value>, base: f64) -> Option<f64> {
    let v = match value? {
        Value::Str(s) => js_trim(s).to_lowercase(),
        Value::Num(n) => js_number(*n).to_lowercase(),
        _ => return None,
    };
    match v.as_str() {
        "smaller" => return Some(base / 1.2),
        "larger" => return Some(base * 1.2),
        "xx-small" => return Some(9.0),
        "x-small" => return Some(10.0),
        "small" => return Some(13.0),
        "medium" => return Some(16.0),
        "large" => return Some(18.0),
        "x-large" => return Some(24.0),
        "xx-large" => return Some(32.0),
        _ => {}
    }
    // `^(\d+(?:\.\d+)?|\.\d+)([a-z%]*)$`
    let b = v.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 {
        if b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
        }
    } else {
        if b.first() != Some(&b'.') || !b.get(1).is_some_and(u8::is_ascii_digit) {
            return None;
        }
        i = 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    }
    let unit = &v[i..];
    if !unit.bytes().all(|c| c.is_ascii_lowercase() || c == b'%') {
        return None;
    }
    let n: f64 = v[..i].parse().ok()?;
    let px = match unit {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "rem" => 16.0,
        "em" => return Some(n * base),
        "ex" | "ch" => return Some(n * 0.5 * base),
        "%" => return Some(n * 0.01 * base),
        _ => return None,
    };
    Some(n * px)
}

/// `fontWeightOf(value, 700, 400)`.
fn font_weight_of(value: Option<&Value>) -> f64 {
    let n = match value {
        Some(Value::Str(s)) if s == "bold" || s == "bolder" => return 700.0,
        Some(Value::Str(s)) => js_to_number(s),
        Some(Value::Num(n)) => *n,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Null) => 0.0,
        _ => f64::NAN,
    };
    if n.is_finite() && n > 0.0 {
        n
    } else {
        400.0
    }
}

// ---- metrics --------------------------------------------------------------------------

/// A horizontal and a vertical length.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Xy {
    pub x: f64,
    pub y: f64,
}

/// `SequenceMetrics`: the config lengths, the fixed lengths and the theme's geometry lengths.
#[derive(Debug, Clone)]
pub(crate) struct Metrics {
    pub actor_margin: f64,
    pub width: f64,
    pub height: f64,
    pub box_margin: Xy,
    pub box_text_margin: Xy,
    pub note_margin: Xy,
    pub activation_width: f64,
    pub wrap_padding: f64,
    pub label_box_width: f64,
    pub label_box_height: f64,
    pub diagram_margin_x: f64,
    pub diagram_margin_y: f64,
    pub bottom_margin_adj: f64,
    pub glyph_band: f64,
    pub message_end_gap: f64,
    pub label_box_extra: f64,
    pub footer_padding: f64,
    pub fixed: &'static Fixed,
    /// Character cells (text output) rather than px.
    pub cells: bool,
}

pub(crate) const FIGURE_LABEL_HEIGHT: f64 = 65.0;
pub(crate) const NUMBER_RADIUS: f64 = 12.0;
pub(crate) const NUMBER_BASELINE: f64 = 4.0;
pub(crate) const NUMBER_FONT_SIZES: [f64; 3] = [12.0, 9.0, 7.0];
pub(crate) const NUMBER_SHIFT: f64 = 6.0;
pub(crate) const NUMBER_SELF_SHIFT: f64 = 10.0;
pub(crate) const NUMBER_CENTRAL_SHIFT: f64 = 5.0;
pub(crate) const NUMBER_CENTRAL_FROM_SHIFT: f64 = 7.5;
pub(crate) const NUMBER_CENTRAL_REVERSE_SHIFT: f64 = 15.0;
pub(crate) const CENTRAL_RADIUS: f64 = 5.0;
pub(crate) const CENTRAL_NUMBER_OFFSET: f64 = 16.5;
pub(crate) const STACK_OFFSET: f64 = 6.0;
pub(crate) const FIGURE_RADIUS: f64 = 22.0;

/// `FixedLengths`: the lengths no config sets.
#[derive(Debug)]
pub(crate) struct Fixed {
    pub message_lead: f64,
    pub message_rise: f64,
    pub self_loop_reach: f64,
    pub self_loop_drop: f64,
    pub self_loop_square_drop: f64,
    pub self_loop_advance: f64,
    pub self_loop_reserve: f64,
    pub self_loop_rise: f64,
    pub lifeline_half: f64,
    pub arrow_gap: f64,
    pub central_offset: f64,
    pub central_bidi_offset: f64,
    pub activation_lead: f64,
    pub activation_min: f64,
    pub activation_short_lead: f64,
    pub activation_short_tail: f64,
    pub activation_rise: f64,
    pub create_gap: f64,
    pub symbol_width: f64,
    pub database_text_margins: f64,
    pub figure_label_height: f64,
    pub number_radius: f64,
    pub number_label_gap: f64,
    pub actor_pad_y: f64,
    pub title_band: f64,
    pub box_label_margins: f64,
    pub stack_offset: f64,
    pub glyph_label_gap: f64,
    pub label_lifeline_gap: f64,
    pub message_lead_lines: f64,
    pub frame_label_slack: f64,
    pub frame_margin_x: f64,
    pub wrap_min_width: f64,
}

/// v12's lengths, in px.
static PX_FIXED: Fixed = Fixed {
    message_lead: 10.0,
    message_rise: 10.0,
    self_loop_reach: 60.0,
    self_loop_drop: 20.0,
    self_loop_square_drop: 25.0,
    self_loop_advance: 30.0,
    self_loop_reserve: 30.0,
    self_loop_rise: 10.0,
    lifeline_half: 1.0,
    arrow_gap: 3.0,
    central_offset: 4.0,
    central_bidi_offset: 6.0,
    activation_lead: 0.0,
    activation_min: 18.0,
    activation_short_lead: 6.0,
    activation_short_tail: 12.0,
    activation_rise: 10.0,
    create_gap: 3.0,
    symbol_width: 36.0,
    database_text_margins: 2.0,
    figure_label_height: FIGURE_LABEL_HEIGHT,
    number_radius: NUMBER_RADIUS,
    number_label_gap: 2.0,
    actor_pad_y: 0.0,
    title_band: 40.0,
    box_label_margins: 8.0,
    stack_offset: STACK_OFFSET,
    glyph_label_gap: 6.0,
    label_lifeline_gap: 6.0,
    message_lead_lines: 1.0,
    frame_label_slack: 0.0,
    frame_margin_x: 0.0,
    wrap_min_width: 0.0,
};

/// The text output's lengths, in cells.
static CELL_FIXED: Fixed = Fixed {
    message_lead: 1.0,
    message_rise: 1.0,
    self_loop_reach: 3.0,
    self_loop_drop: 1.0,
    self_loop_square_drop: 1.0,
    self_loop_advance: 2.0,
    self_loop_reserve: 0.0,
    self_loop_rise: 1.0,
    lifeline_half: 1.0,
    arrow_gap: 0.0,
    central_offset: 1.0,
    central_bidi_offset: 1.0,
    activation_lead: 0.0,
    activation_min: 1.0,
    activation_short_lead: 0.0,
    activation_short_tail: 1.0,
    activation_rise: 1.0,
    create_gap: 0.0,
    symbol_width: 0.0,
    database_text_margins: 0.0,
    figure_label_height: 0.0,
    number_radius: 0.0,
    number_label_gap: 0.0,
    actor_pad_y: 1.0,
    title_band: 2.0,
    box_label_margins: 2.0,
    stack_offset: 0.0,
    glyph_label_gap: 0.0,
    label_lifeline_gap: 0.0,
    message_lead_lines: 0.0,
    frame_label_slack: 4.0,
    frame_margin_x: 2.0,
    wrap_min_width: 19.0,
};

/// `glyphLifeline`: where the lifeline starts below the top of a drawn symbol.
pub(crate) fn glyph_lifeline(kind: ParticipantKind) -> f64 {
    match kind {
        ParticipantKind::Actor | ParticipantKind::Boundary => 80.0,
        ParticipantKind::Control | ParticipantKind::Entity => 75.0,
        _ => 0.0,
    }
}

/// `symbolLabelTop`: where a drawn symbol's label row starts below the top of its box.
pub(crate) fn symbol_label_top(kind: ParticipantKind) -> f64 {
    match kind {
        ParticipantKind::Database | ParticipantKind::Actor => 35.0,
        ParticipantKind::Control => 34.0,
        ParticipantKind::Entity | ParticipantKind::Boundary => 36.0,
        _ => 0.0,
    }
}

const MAX_CONFIG: f64 = 1e4;

impl Metrics {
    /// `sequenceMetrics(units, config.sequence, theme)`.
    pub(crate) fn of(seq: Option<&Map>, ctx: &RenderContext<'_>) -> Metrics {
        let units = ctx.units;
        let cells = units.cells;
        let get = |k: &str| config_number(seq.and_then(|m| m.get(k)), 0.0, MAX_CONFIG);
        // A px default and its least value, and the cells' two.
        let pick = |px: (f64, f64), cell: (f64, f64)| if cells { cell } else { px };
        let along_x = |k: &str, px, cell| {
            let (default, min) = pick(px, cell);
            get(k).map_or(default, |v| units.x_from_px(v, min))
        };
        let along_y = |k: &str, px, cell| {
            let (default, min) = pick(px, cell);
            get(k).map_or(default, |v| units.y_from_px(v, min))
        };
        let xy = |k: &str, px: f64, (x, y): (f64, f64)| Xy {
            x: along_x(k, (px, 0.0), (x, x)),
            y: along_y(k, (px, 0.0), (y, y)),
        };
        let themed = |name: &str| {
            let v = ctx.theme.number(name);
            if !cells && v.is_finite() && v > 0.0 {
                v.min(MAX_CONFIG)
            } else {
                0.0
            }
        };
        Metrics {
            glyph_band: themed("actorGlyphBand"),
            message_end_gap: themed("messageEndGap"),
            label_box_extra: themed("labelBoxExtraHeight"),
            footer_padding: themed("actorFooterPadding"),
            actor_margin: along_x("actorMargin", (50.0, 0.0), (6.0, 2.0)),
            width: along_x("width", (150.0, 0.0), (5.0, 5.0)),
            height: along_y("height", (65.0, 0.0), (3.0, 3.0)),
            activation_width: along_x("activationWidth", (10.0, 1.0), (2.0, 2.0)),
            wrap_padding: along_x("wrapPadding", (10.0, 0.0), (2.0, 2.0)),
            label_box_width: along_x("labelBoxWidth", (50.0, 0.0), (6.0, 4.0)),
            label_box_height: along_y("labelBoxHeight", (20.0, 0.0), (1.0, 1.0)),
            diagram_margin_x: along_x("diagramMarginX", (50.0, 0.0), (0.0, 0.0)),
            diagram_margin_y: along_y("diagramMarginY", (10.0, 0.0), (0.0, 0.0)),
            bottom_margin_adj: along_y("bottomMarginAdj", (1.0, 0.0), (0.0, 0.0)),
            box_margin: xy("boxMargin", 10.0, (1.0, 1.0)),
            box_text_margin: xy("boxTextMargin", 5.0, (1.0, 0.0)),
            note_margin: xy("noteMargin", 10.0, (2.0, 1.0)),
            fixed: if cells { &CELL_FIXED } else { &PX_FIXED },
            cells,
        }
    }

    /// What wrapped text fits.
    pub(crate) fn wrap_width(&self) -> f64 {
        self.width.max(self.fixed.wrap_min_width)
    }

    /// Half of `v`, in whole cells.
    pub(crate) fn half(&self, v: f64) -> f64 {
        if self.cells {
            (v / 2.0).floor()
        } else {
            v / 2.0
        }
    }
}

// ---- env ------------------------------------------------------------------------------

/// The fonts labels are measured (and drawn) in.
#[derive(Debug, Clone)]
pub(crate) struct Fonts {
    pub actor: FontKey,
    pub message: FontKey,
    pub note: FontKey,
    pub title: FontKey,
}

/// `fontsOf`.
pub(crate) fn fonts_of(ctx: &RenderContext<'_>) -> Fonts {
    let seq = ctx.config.at("sequence").and_then(Value::as_obj);
    let family = ctx.theme.value("fontFamily");
    let size = ctx.theme.number("fontSize");
    let root = font_size_px(ctx.config.at("fontSize"), size);
    let text = match root {
        Some(r) if r > 0.0 => r,
        _ => size,
    };
    let font = |prefix: &str| {
        let get = |k: &str| seq.and_then(|m| m.get(&format!("{prefix}{k}")));
        let safe = match get("FontFamily") {
            Some(Value::Str(f)) if !js_trim(f).is_empty() => check_font_family(f),
            _ => None,
        };
        let s = font_size_px(get("FontSize"), size);
        FontKey {
            family: safe.unwrap_or_else(|| family.clone()),
            size: match s {
                Some(s) if s > 0.0 => s,
                _ => text,
            },
            weight: font_weight_of(get("FontWeight")),
        }
    };
    Fonts {
        actor: font("actor"),
        message: font("message"),
        note: font("note"),
        title: FontKey {
            family: family.clone(),
            size,
            weight: 400.0,
        },
    }
}

/// One participant's column while the layout runs.
#[derive(Debug, Clone)]
pub(crate) struct Column {
    pub label: MeasuredLabel,
    pub width: f64,
    pub height: f64,
    pub margin: f64,
    pub x: f64,
    pub top: f64,
    pub stopy: Option<f64>,
    pub visible: bool,
}

/// What a label's text is written in (`Frame`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Frame {
    Plain,
    /// A fragment's title.
    Brackets,
    /// A message's sequence number, which text writes before it.
    Number(f64),
}

/// What every step of the layout shares (`Env`).
pub(crate) struct Env<'a> {
    pub model: &'a SequenceModel,
    pub ctx: &'a RenderContext<'a>,
    pub m: Metrics,
    pub fonts: Fonts,
    pub seq: Option<&'a Map>,
    pub auto_wrap: bool,
    pub mirror: bool,
    pub right_angles: bool,
    /// The sequence number of each numbered message, by message index.
    pub numbers: Vec<Option<f64>>,
    pub columns: Vec<Column>,
    /// Each participant id's place in the declaration order.
    pub index: HashMap<&'a str, usize>,
    always_markdown: bool,
}

impl<'a> Env<'a> {
    fn new(model: &'a SequenceModel, ctx: &'a RenderContext<'a>) -> Env<'a> {
        let seq = ctx.config.at("sequence").and_then(Value::as_obj);
        let flag = |k: &str| seq.and_then(|m| m.get(k)).and_then(Value::as_bool);
        let numbers = sequence_numbers(model, flag("showSequenceNumbers") == Some(true));
        Env {
            model,
            ctx,
            m: Metrics::of(seq, ctx),
            fonts: fonts_of(ctx),
            seq,
            auto_wrap: ctx.config.at("wrap") == Some(&Value::Bool(true))
                || flag("wrap") == Some(true),
            mirror: flag("mirrorActors") != Some(false),
            right_angles: !ctx.units.cells && flag("rightAngles") == Some(true),
            numbers,
            columns: Vec::new(),
            index: model
                .participants
                .iter()
                .enumerate()
                .map(|(i, p)| (p.id.as_str(), i))
                .collect(),
            always_markdown: matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true))),
        }
    }

    /// The label written as `text` laid out in `font`, wrapped at `max`.
    pub(crate) fn measure(
        &self,
        text: &str,
        font: &FontKey,
        max: f64,
        keep_words: bool,
        frame: Frame,
    ) -> MeasuredLabel {
        let source = label_source(text, false, self.always_markdown);
        let read = match frame {
            Frame::Plain => source.text,
            Frame::Brackets => format!("[{}]", source.text),
            Frame::Number(n) if source.text.is_empty() => format!("{}.", js_number(n)),
            Frame::Number(n) => format!("{}. {}", js_number(n), source.text),
        };
        layout_label(
            &read,
            font,
            if max > 0.0 { max } else { 1.0 },
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                style: 0,
                keep_words,
                inline: Some(&self.ctx.inline),
            },
        )
    }

    /// `messageFrame`.
    pub(crate) fn message_frame(&self, s: &Message) -> Frame {
        match self.numbers[s.index] {
            Some(n) if self.m.cells => Frame::Number(n),
            _ => Frame::Plain,
        }
    }

    pub(crate) fn col(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    pub(crate) fn kind(&self, c: usize) -> ParticipantKind {
        self.model.participants[c].kind
    }

    /// The x of a column's lifeline.
    pub(crate) fn center(&self, c: usize) -> f64 {
        let col = &self.columns[c];
        col.x + self.m.half(col.width)
    }

    pub(crate) fn seq_value(&self, key: &str) -> Option<&Value> {
        self.seq.and_then(|m| m.get(key))
    }
}

/// `sequenceNumbers`.
fn sequence_numbers(model: &SequenceModel, show: bool) -> Vec<Option<f64>> {
    let mut out = vec![None; model.messages];
    let mut index = 1.0;
    let mut step = 1.0;
    let mut shown = show;
    let or_keep = |v: Option<f64>, cur: f64| match v {
        Some(v) if v != 0.0 && !v.is_nan() => v,
        _ => cur,
    };
    walk(&model.statements, &mut |s| match s {
        Statement::Autonumber {
            start,
            step: st,
            visible,
        } => {
            index = or_keep(*start, index);
            step = or_keep(st.or(start.map(|_| 1.0)), step);
            shown = *visible || show;
        }
        Statement::Message(m) => {
            if shown {
                out[m.index] = Some(index);
            }
            index = js_round((index + step) * 100.0) / 100.0;
        }
        _ => {}
    });
    out
}

/// `alignX`: the x of a label of width `w` aligned in `lo..hi`, `pad` in from its sides.
pub(crate) fn align_x(
    m: &Metrics,
    align: Option<&Value>,
    lo: f64,
    hi: f64,
    w: f64,
    pad: f64,
) -> f64 {
    match align.and_then(Value::as_str) {
        Some("left") => lo + pad,
        Some("right") => hi - pad - w,
        _ => lo + m.half(hi - lo - w),
    }
}

// ---- types ----------------------------------------------------------------------------

/// A laid-out rectangle.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `PlacedLabel`.
#[derive(Debug, Clone)]
pub(crate) struct Placed {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: MeasuredLabel,
}

impl Placed {
    pub(crate) fn new(text: MeasuredLabel, x: f64, y: f64) -> Placed {
        Placed {
            x,
            y,
            width: text.width,
            height: text.height,
            text,
        }
    }

    pub(crate) fn cx(&self) -> f64 {
        self.x + self.width / 2.0
    }

    pub(crate) fn cy(&self) -> f64 {
        self.y + self.height / 2.0
    }

    fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

/// `GlyphBand`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GlyphBand {
    pub height: f64,
    pub top: f64,
    pub bottom: f64,
}

/// `ParticipantLayout`.
#[derive(Debug, Clone)]
pub(crate) struct ParticipantLayout {
    /// Index into the model's participants.
    pub index: usize,
    pub label: MeasuredLabel,
    pub x: f64,
    pub width: f64,
    pub height: f64,
    pub label_y: f64,
    pub bottom_label_y: Option<f64>,
    pub band: Option<GlyphBand>,
    pub stack_inset: Option<f64>,
    pub top: f64,
    pub bottom: Option<f64>,
    pub lifeline_x: f64,
    pub y1: f64,
    pub y2: f64,
}

/// `MessageLayout`.
#[derive(Debug, Clone)]
pub(crate) struct MessageLayout<'a> {
    pub msg: &'a Message,
    pub y: f64,
    pub start_x: f64,
    pub stop_x: f64,
    pub label: Option<Placed>,
    /// The self loop's far x and the y where it comes back.
    pub self_loop: Option<(f64, f64)>,
    /// The sequence number and the x of its centre.
    pub number: Option<(f64, f64)>,
}

/// `ActivationLayout`.
#[derive(Debug, Clone)]
pub(crate) struct ActivationLayout<'a> {
    pub participant: &'a str,
    pub ast: Option<&'a str>,
    pub message: Option<&'a str>,
    pub rect: Rect,
    pub depth: usize,
}

/// `NoteLayout`.
#[derive(Debug, Clone)]
pub(crate) struct NoteLayout<'a> {
    pub note: &'a super::Note,
    pub rect: Rect,
    pub label: Placed,
}

/// `FragmentSectionLayout`.
#[derive(Debug, Clone)]
pub(crate) struct SectionLayout<'a> {
    pub ast: Option<&'a str>,
    pub y: f64,
    pub label: Option<Placed>,
}

/// `FragmentLayout`.
#[derive(Debug, Clone)]
pub(crate) struct FragmentLayout<'a> {
    pub fragment: &'a super::Fragment,
    pub rect: Rect,
    pub tab: Placed,
    pub title: Option<Placed>,
    pub sections: Vec<SectionLayout<'a>>,
}

/// `RectLayout`.
#[derive(Debug, Clone)]
pub(crate) struct RectLayout<'a> {
    pub rect_stmt: &'a super::SeqRect,
    pub rect: Rect,
}

/// `BoxLayout`.
#[derive(Debug, Clone)]
pub(crate) struct BoxLayout<'a> {
    pub seq_box: &'a SeqBox,
    pub rect: Rect,
    pub label: Option<Placed>,
}

/// `SequenceLayout`.
pub(crate) struct SequenceLayout<'a> {
    pub participants: Vec<ParticipantLayout>,
    pub boxes: Vec<BoxLayout<'a>>,
    pub messages: Vec<MessageLayout<'a>>,
    pub activations: Vec<ActivationLayout<'a>>,
    pub notes: Vec<NoteLayout<'a>>,
    pub fragments: Vec<FragmentLayout<'a>>,
    pub rects: Vec<RectLayout<'a>>,
    pub title: Option<Placed>,
    pub bounds: Rect,
    pub fonts: Fonts,
}

// ---- bounds ---------------------------------------------------------------------------

/// An extent: each side `None` until something is inserted.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Extent {
    pub startx: Option<f64>,
    pub stopx: Option<f64>,
    pub starty: Option<f64>,
    pub stopy: Option<f64>,
}

fn lower(a: Option<f64>, b: f64) -> f64 {
    a.map_or(b, |a| a.min(b))
}

fn upper(a: Option<f64>, b: f64) -> f64 {
    a.map_or(b, |a| a.max(b))
}

impl Extent {
    fn grow(&mut self, sx: f64, sy: f64, ex: f64, ey: f64) {
        self.startx = Some(lower(self.startx, sx));
        self.starty = Some(lower(self.starty, sy));
        self.stopx = Some(upper(self.stopx, ex));
        self.stopy = Some(upper(self.stopy, ey));
    }
}

/// The running bounds (`Bounds`).
pub(crate) struct Bounds {
    pub data: Extent,
    pub frames: Vec<Extent>,
    pub y: f64,
    margin: Xy,
}

impl Bounds {
    fn new(margin: Xy) -> Bounds {
        Bounds {
            data: Extent::default(),
            frames: Vec::new(),
            y: 0.0,
            margin,
        }
    }

    /// Grows the drawing and every open frame to hold the box.
    pub(crate) fn insert(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        let sx = x1.min(x2);
        let ex = x1.max(x2);
        let sy = y1.min(y2);
        let ey = y1.max(y2);
        self.data.grow(sx, sy, ex, ey);
        let count = self.frames.len();
        for (i, frame) in self.frames.iter_mut().enumerate() {
            let k = (count - i) as f64;
            let nx = k * self.margin.x;
            let ny = k * self.margin.y;
            frame.grow(sx - nx, sy - ny, ex + nx, ey + ny);
            self.data.grow(sx - nx, sy - ny, ex + nx, ey + ny);
        }
    }

    /// Moves the vertical position down.
    pub(crate) fn bump(&mut self, dy: f64) {
        self.y += dy;
        self.data.stopy = Some(upper(self.data.stopy, self.y));
    }

    pub(crate) fn open(&mut self) {
        self.frames.push(Extent {
            starty: Some(self.y),
            ..Extent::default()
        });
    }
}

// ---- columns --------------------------------------------------------------------------

/// v12 `actorStackHeight`.
fn band_stack(m: &Metrics, text: f64) -> f64 {
    m.glyph_band + m.fixed.glyph_label_gap + text + m.fixed.label_lifeline_gap
}

/// `measureColumns`.
fn measure_columns(env: &Env<'_>) -> Vec<Column> {
    let m = &env.m;
    let mut out = Vec::with_capacity(env.model.participants.len());
    let mut row_height = m.height;
    for p in &env.model.participants {
        let wrap = p.wrap.unwrap_or(env.auto_wrap);
        let label = env.measure(
            &p.label,
            &env.fonts.actor,
            if wrap {
                m.wrap_width() - 2.0 * m.wrap_padding
            } else {
                f64::INFINITY
            },
            false,
            Frame::Plain,
        );
        let width = m.width.max(label.width + 2.0 * m.wrap_padding);
        let stack = if m.glyph_band > 0.0 {
            band_stack(m, label.height)
        } else {
            0.0
        };
        let height = m
            .height
            .max(label.height + 2.0 * m.fixed.actor_pad_y)
            .max(stack);
        row_height = row_height.max(height);
        out.push(Column {
            label,
            width,
            height,
            margin: m.actor_margin,
            x: 0.0,
            top: 0.0,
            stopy: None,
            visible: true,
        });
    }
    for c in &mut out {
        c.height = row_height;
    }
    if env.seq_value("hideUnusedParticipants") == Some(&Value::Bool(true)) {
        let mut used = vec![false; out.len()];
        walk(&env.model.statements, &mut |s| {
            let mut mark = |id: &str| {
                if let Some(i) = env.col(id) {
                    used[i] = true;
                }
            };
            match s {
                Statement::Message(m) => {
                    mark(&m.from);
                    mark(&m.to);
                }
                Statement::Note(n) => n.participants.iter().for_each(|p| mark(p)),
                Statement::Activation { participant, .. } => mark(participant),
                _ => {}
            }
        });
        for (c, u) in out.iter_mut().zip(used) {
            c.visible = u;
        }
    }
    out
}

/// The ids whose gap a message or note widens, and by how much.
fn gaps_widened(env: &Env<'_>, s: &Statement, out: &mut Vec<(usize, f64)>) {
    let (from, to, text, wrap, font) = match s {
        Statement::Message(m) => (&m.from, &m.to, &m.text, m.wrap, &env.fonts.message),
        Statement::Note(n) => (
            &n.participants[0],
            n.participants.get(1).unwrap_or(&n.participants[0]),
            &n.text,
            n.wrap,
            &env.fonts.note,
        ),
        _ => return,
    };
    let (Some(fi), Some(ti)) = (env.col(from), env.col(to)) else {
        return;
    };
    let m = &env.m;
    let wrap = wrap.unwrap_or(env.auto_wrap);
    let max = if wrap {
        m.wrap_width() - 2.0 * m.wrap_padding
    } else {
        f64::INFINITY
    };
    let frame = match s {
        Statement::Message(m) => env.message_frame(m),
        _ => Frame::Plain,
    };
    let w = env.measure(text, font, max, false, frame).width + 2.0 * m.wrap_padding;
    let n = env.columns.len();
    let prev = |i: usize| i.checked_sub(1);
    let next = |i: usize| (i + 1 < n).then_some(i + 1);
    if let Statement::Note(note) = s {
        match note.placement {
            super::Placement::Right => {
                if next(ti).is_some() {
                    out.push((fi, w));
                }
            }
            super::Placement::Left => {
                if let Some(p) = prev(ti) {
                    out.push((p, w));
                }
            }
            super::Placement::Over if m.cells && fi != ti => {
                // `cellNoteGaps`: a note over two neighbours is as wide as their gap.
                let left = fi.min(ti);
                if fi.max(ti) == left + 1 {
                    out.push((left, w - 2.0 * m.actor_margin));
                }
            }
            super::Placement::Over => {
                if let Some(p) = prev(ti) {
                    out.push((p, m.half(w)));
                }
                if next(ti).is_some() {
                    out.push((fi, m.half(w)));
                }
            }
        }
        return;
    }
    if next(ti) == Some(fi) {
        out.push((ti, w));
    } else if prev(ti) == Some(fi) {
        out.push((fi, w));
    } else if fi == ti {
        out.push((fi, if m.cells { w } else { m.half(w) }));
    }
}

/// `actorMargins`: grows the gap after each column to hold the widest message or note next
/// to it.
fn actor_margins(env: &mut Env<'_>) {
    let mut widths: Vec<Option<f64>> = vec![None; env.columns.len()];
    let mut gaps = Vec::new();
    walk(&env.model.statements, &mut |s| {
        gaps.clear();
        gaps_widened(env, s, &mut gaps);
        for &(id, w) in &gaps {
            widths[id] = Some(widths[id].map_or(w, |o: f64| o.max(w)));
        }
    });
    let m = env.m.clone();
    let am = m.actor_margin;
    for (i, w) in widths.into_iter().enumerate() {
        let Some(w) = w else { continue };
        let next = env.columns.get(i + 1).map_or(0.0, |n| m.half(n.width));
        let c = &mut env.columns[i];
        let need = w + am - m.half(c.width) - next;
        c.margin = need.max(am);
    }
}

struct BoxSizes {
    labels: Vec<Option<MeasuredLabel>>,
    margins: Vec<f64>,
    label_height: f64,
}

/// Boxes with a visible member.
fn shown(env: &Env<'_>, b: &SeqBox) -> bool {
    b.participants
        .iter()
        .any(|id| env.col(id).is_some_and(|i| env.columns[i].visible))
}

/// `boxSizes`: room on each side of a box so that its label fits.
fn box_sizes(env: &Env<'_>) -> BoxSizes {
    let m = &env.m;
    let n = env.model.boxes.len();
    let mut out = BoxSizes {
        labels: vec![None; n],
        margins: vec![0.0; n],
        label_height: 0.0,
    };
    for (bi, b) in env.model.boxes.iter().enumerate() {
        if !shown(env, b) {
            continue;
        }
        let mut total = 0.0;
        for id in &b.participants {
            if let Some(i) = env.col(id) {
                total += env.columns[i].width + env.columns[i].margin;
            }
        }
        total += m.fixed.box_label_margins * m.box_margin.x - 2.0 * m.box_text_margin.x;
        let wrap = b.wrap.unwrap_or(env.auto_wrap);
        let max = if wrap {
            total - 2.0 * m.wrap_padding
        } else {
            f64::INFINITY
        };
        let text = env.measure(&b.label, &env.fonts.message, max, false, Frame::Plain);
        out.label_height = out.label_height.max(text.height);
        let min = total.max(text.width + 2.0 * m.wrap_padding + m.fixed.frame_label_slack);
        out.margins[bi] = m.box_text_margin.x + 0f64.max(m.half(min - total));
        out.labels[bi] = Some(text);
    }
    out
}

struct BoxGeom {
    index: usize,
    x: f64,
    width: f64,
}

/// `placeColumns`: the visible columns left to right, boxes around their members.
fn place_columns(
    env: &mut Env<'_>,
    sizes: &BoxSizes,
    b: &mut Bounds,
    grow: &[(f64, f64)],
) -> Vec<BoxGeom> {
    let m = env.m.clone();
    let bmx = m.box_margin.x;
    let grown = |i: usize| grow.get(i).copied().unwrap_or_default();
    let left_of = |i: usize| sizes.margins[i] + grown(i).0;
    let right_of = |i: usize| sizes.margins[i] + grown(i).1;
    let mut out: Vec<BoxGeom> = Vec::new();
    let mut geom: HashMap<usize, usize> = HashMap::new();
    let mut prev_width = 0.0;
    let mut prev_margin = 0.0;
    let mut prev_box: Option<usize> = None;
    for ci in 0..env.columns.len() {
        if !env.columns[ci].visible {
            continue;
        }
        let p = &env.model.participants[ci];
        let index = p.boxed;
        let g = index.and_then(|i| geom.get(&i).copied());
        if let Some(pb) = prev_box {
            if Some(pb) != g {
                prev_margin += bmx + right_of(out[pb].index);
            }
        }
        let g = match (index, g) {
            (Some(bi), None) => {
                out.push(BoxGeom {
                    index: bi,
                    x: prev_width + prev_margin,
                    width: 0.0,
                });
                geom.insert(bi, out.len() - 1);
                prev_margin += left_of(bi);
                Some(out.len() - 1)
            }
            (_, Some(g)) => {
                if Some(g) != prev_box {
                    prev_margin += left_of(out[g].index);
                }
                Some(g)
            }
            _ => None,
        };
        let c = &mut env.columns[ci];
        if p.created_by.is_some() {
            prev_margin += m.half(c.width);
        }
        c.x = prev_width + prev_margin;
        c.top = b.y;
        b.insert(c.x, 0.0, c.x + c.width, c.height);
        prev_width += c.width + prev_margin;
        if let Some(g) = g {
            out[g].width = prev_width + right_of(out[g].index) - out[g].x;
        }
        prev_margin = c.margin;
        prev_box = g;
    }
    out
}

/// The x span of the visible columns.
pub(crate) fn column_span(env: &Env<'_>) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for c in env.columns.iter().filter(|c| c.visible) {
        lo = lo.min(c.x);
        hi = hi.max(c.x + c.width);
    }
    if lo == f64::INFINITY {
        (0.0, env.m.label_box_width)
    } else {
        (lo, hi)
    }
}

// ---- layout ---------------------------------------------------------------------------

struct Labels {
    label_y: f64,
    bottom_label_y: Option<f64>,
    band: Option<GlyphBand>,
    stack_inset: Option<f64>,
}

fn is_glyph(kind: ParticipantKind) -> bool {
    matches!(
        kind,
        ParticipantKind::Actor
            | ParticipantKind::Boundary
            | ParticipantKind::Control
            | ParticipantKind::Entity
            | ParticipantKind::Database
    )
}

/// From the top of a participant's box to the centre of its label, and the glyph band.
fn labels(env: &Env<'_>, ci: usize) -> Labels {
    let m = &env.m;
    let c = &env.columns[ci];
    let kind = env.kind(ci);
    let neo = m.glyph_band > 0.0;
    let mut out = Labels {
        label_y: 0.0,
        bottom_label_y: None,
        band: None,
        stack_inset: None,
    };
    if kind == ParticipantKind::Collections {
        let inset = if neo { m.fixed.stack_offset } else { 0.0 };
        out.label_y = m.fixed.stack_offset + m.half(c.height - inset);
        if neo {
            out.stack_inset = Some(inset);
        }
        return out;
    }
    if !neo {
        let row = if kind == ParticipantKind::Actor && m.fixed.figure_label_height > 0.0 {
            m.fixed.figure_label_height
        } else {
            c.height
        };
        let top = if m.cells { 0.0 } else { symbol_label_top(kind) };
        out.label_y = top + m.half(row);
        return out;
    }
    if !is_glyph(kind) {
        out.label_y = m.half(c.height);
        return out;
    }
    let text = c.label.height;
    let band = GlyphBand {
        height: m.glyph_band,
        top: c.height - m.fixed.label_lifeline_gap - text - m.fixed.glyph_label_gap,
        bottom: m.fixed.label_lifeline_gap + m.glyph_band,
    };
    out.label_y = c.height - m.fixed.label_lifeline_gap - m.half(text);
    out.bottom_label_y = Some(band.bottom + m.fixed.glyph_label_gap + m.half(text));
    out.band = Some(band);
    out
}

/// `LABEL_ROUNDS`.
const LABEL_ROUNDS: usize = 2;

/// `layoutSequence`: text widens the gaps its labels do not fit in, then the boxes around
/// what they do not hold.
pub(crate) fn layout<'a>(
    model: &'a SequenceModel,
    ctx: &'a RenderContext<'a>,
) -> SequenceLayout<'a> {
    let mut first = layout_once(model, ctx, &[], &[]);
    if !ctx.units.cells {
        return first;
    }
    let mut gaps = vec![0.0; model.participants.len()];
    for _ in 0..LABEL_ROUNDS {
        let more = label_room(model, &first);
        if more.is_empty() {
            break;
        }
        for (i, d) in more {
            gaps[i] += d;
        }
        first = layout_once(model, ctx, &[], &gaps);
    }
    let grow = box_growth(model, &first);
    if grow.is_empty() {
        first
    } else {
        layout_once(model, ctx, &grow, &gaps)
    }
}

/// `labelRoom`: by column, how much the gap after it lacks for the labels across it.
fn label_room(model: &SequenceModel, layout: &SequenceLayout<'_>) -> HashMap<usize, f64> {
    let mut out: HashMap<usize, f64> = HashMap::new();
    let shown: HashMap<&str, usize> = layout
        .participants
        .iter()
        .enumerate()
        .map(|(k, p)| (model.participants[p.index].id.as_str(), k))
        .collect();
    // `boxBorders`.
    let mut box_of: HashMap<&str, usize> = HashMap::new();
    let mut borders: Vec<f64> = Vec::new();
    for (k, b) in layout.boxes.iter().enumerate() {
        borders.extend([b.rect.x, b.rect.x + b.rect.width - 1.0]);
        for id in &b.seq_box.participants {
            box_of.insert(id, k);
        }
    }
    let at = |k: usize| layout.participants[k].lifeline_x;
    let id = |k: usize| model.participants[layout.participants[k].index].id.as_str();
    for msg in &layout.messages {
        let Some(label) = msg.label.as_ref().filter(|_| msg.msg.from != msg.msg.to) else {
            continue;
        };
        let (Some(&a), Some(&b)) = (
            shown.get(msg.msg.from.as_str()),
            shown.get(msg.msg.to.as_str()),
        ) else {
            continue;
        };
        let (left, right) = if at(a) < at(b) { (a, b) } else { (b, a) };
        let (lo, hi) = (at(left), at(right));
        if label.x > lo && label.x + label.width - 1.0 < hi {
            continue;
        }
        let Some(before) = right.checked_sub(1) else {
            continue;
        };
        // `clearGapCells`.
        let between = || borders.iter().copied().filter(|&c| c > lo && c < hi);
        let clear = if between().next().is_none() {
            hi - lo - 1.0
        } else {
            let x = at(before);
            let of = |k: usize| box_of.get(id(k)).copied();
            let (box_before, box_right) = (of(before), of(right));
            let gap_lo = match box_before {
                Some(b) if box_before != box_right => {
                    let r = &layout.boxes[b].rect;
                    r.x + r.width - 1.0
                }
                _ => between().filter(|&c| c < x).fold(lo, f64::max),
            };
            let gap_hi = match box_right {
                Some(b) if box_right != box_before => layout.boxes[b].rect.x,
                _ => hi,
            };
            gap_hi - gap_lo - 1.0
        };
        let short = label.width + 4.0 - clear;
        if short > 0.0 {
            let column = layout.participants[before].index;
            let gap = out.entry(column).or_insert(0.0);
            *gap = gap.max(short);
        }
    }
    out
}

/// `boxGrowth`: by box, the room on each side for the loops and notes of its members; empty
/// when none needs any.
fn box_growth(model: &SequenceModel, layout: &SequenceLayout<'_>) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for b in &layout.boxes {
        let members: std::collections::HashSet<&str> =
            b.seq_box.participants.iter().map(String::as_str).collect();
        let right = b.rect.x + b.rect.width - 1.0;
        let mut lo = b.rect.x;
        let mut hi = right;
        for msg in &layout.messages {
            let Some((far, _)) = msg.self_loop else {
                continue;
            };
            if members.contains(msg.msg.from.as_str()) {
                let label = msg.label.as_ref().map_or(0.0, |l| l.x + l.width - 1.0);
                hi = hi.max(far + 2.0).max(label + 2.0);
            }
        }
        for n in &layout.notes {
            if n.note
                .participants
                .iter()
                .all(|id| members.contains(id.as_str()))
            {
                lo = lo.min(n.rect.x - 2.0);
                hi = hi.max(n.rect.x + n.rect.width + 1.0);
            }
        }
        if lo < b.rect.x || hi > right {
            out.resize(model.boxes.len(), (0.0, 0.0));
            if let Some(i) = model.boxes.iter().position(|m| std::ptr::eq(m, b.seq_box)) {
                out[i] = (b.rect.x - lo, hi - right);
            }
        }
    }
    out
}

/// `layoutOnce`: `grow` by box and `gaps` by column, empty for none.
fn layout_once<'a>(
    model: &'a SequenceModel,
    ctx: &'a RenderContext<'a>,
    grow: &[(f64, f64)],
    gaps: &[f64],
) -> SequenceLayout<'a> {
    let mut env = Env::new(model, ctx);
    env.columns = measure_columns(&env);
    actor_margins(&mut env);
    for (c, d) in env.columns.iter_mut().zip(gaps) {
        c.margin += d;
    }
    let sizes = box_sizes(&env);
    let m = env.m.clone();
    let mut b = Bounds::new(Xy {
        x: m.box_margin.x + m.fixed.frame_margin_x,
        y: m.box_margin.y,
    });
    let any_shown = model.boxes.iter().any(|bx| shown(&env, bx));
    if any_shown {
        b.bump(m.box_margin.y);
        if model
            .boxes
            .iter()
            .any(|bx| shown(&env, bx) && !bx.label.is_empty())
        {
            b.bump(sizes.label_height);
        }
    }
    let boxes = place_columns(&mut env, &sizes, &mut b, grow);
    let row_height = env.columns.first().map_or(m.height, |c| c.height);
    let mut first = row_height;
    for (ci, c) in env.columns.iter().enumerate() {
        if c.visible && model.participants[ci].created_by.is_none() {
            first = first.max(labels(&env, ci).label_y + m.half(c.label.height));
        }
    }
    b.bump(first);

    // The cells labels stay clear of: the boxes' sides.
    let pad = 2.0 * m.box_margin.x;
    let borders: Vec<f64> = boxes
        .iter()
        .filter(|_| m.cells)
        .flat_map(|g| [g.x - pad, g.x + g.width + pad - 1.0])
        .collect();
    let geometry = geometry::geometry_of(&model.statements, &env, &borders);
    let mut rows = rows::Rows::new(&mut env, geometry, &mut b, &borders);
    rows.statements(&model.statements);
    let rows::Rows {
        messages,
        notes,
        activations,
        fragments,
        rects,
        ..
    } = rows;

    let mut footer = b.y + 2.0 * m.box_margin.y;
    for a in &activations {
        footer = footer.max(a.rect.y + a.rect.height);
    }
    if env.mirror {
        b.bump(footer - b.y);
        b.bump(row_height + m.box_margin.y);
    }
    let participants = participant_layouts(&env, footer);
    let box_layouts: Vec<BoxLayout<'a>> = boxes
        .iter()
        .map(|g| {
            let height = b.y;
            b.insert(g.x, 0.0, g.x + g.width, height);
            let y = -m.half(m.box_margin.y);
            let label_y = m.box_text_margin.y + m.half(sizes.label_height);
            let label = sizes.labels[g.index]
                .as_ref()
                .filter(|t| !t.lines.is_empty())
                .map(|t| {
                    Placed::new(
                        t.clone(),
                        g.x + m.half(g.width - t.width),
                        label_y - m.half(t.height),
                    )
                });
            BoxLayout {
                seq_box: &model.boxes[g.index],
                rect: Rect {
                    x: g.x - pad,
                    y,
                    width: g.width + 2.0 * pad,
                    height: height + m.box_margin.y - y,
                },
                label,
            }
        })
        .collect();
    if any_shown {
        b.bump(m.box_margin.y);
    }
    let mut out = SequenceLayout {
        participants,
        boxes: box_layouts,
        messages,
        activations,
        notes,
        fragments: fragments.into_iter().flatten().collect(),
        rects: rects.into_iter().flatten().collect(),
        title: None,
        bounds: Rect::default(),
        fonts: env.fonts.clone(),
    };
    let mut band = 0.0;
    if let Some(t) = model.title.as_deref().filter(|t| !t.is_empty()) {
        let text = env.measure(t, &env.fonts.title, f64::INFINITY, false, Frame::Plain);
        let sx = b.data.startx.unwrap_or(0.0);
        let ex = b.data.stopx.unwrap_or(0.0);
        let top = b.data.starty.unwrap_or(0.0) - m.diagram_margin_y - m.fixed.title_band;
        let w = text.width;
        let h = text.height;
        out.title = Some(Placed::new(
            text,
            sx + m.half(ex - sx - w),
            top + m.half(m.fixed.title_band - h),
        ));
        band = m.fixed.title_band;
    }
    // v12's viewBox.
    let sx = b.data.startx.unwrap_or(0.0);
    let ex = b.data.stopx.unwrap_or(0.0);
    let sy = b.data.starty.unwrap_or(0.0);
    let ey = b.data.stopy.unwrap_or(0.0);
    let mut height = ey - sy + 2.0 * m.diagram_margin_y + band;
    if env.mirror {
        height += m.bottom_margin_adj - m.box_margin.y;
    }
    if !model.participants.is_empty() {
        height += m.footer_padding;
    }
    let view = Rect {
        x: sx - m.diagram_margin_x,
        y: sy - m.diagram_margin_y - band,
        width: ex - sx + 2.0 * m.diagram_margin_x,
        height,
    };
    out.bounds = enclose(view, &out);
    out
}

fn participant_layouts(env: &Env<'_>, footer: f64) -> Vec<ParticipantLayout> {
    let m = &env.m;
    let mut out = Vec::new();
    for (ci, c) in env.columns.iter().enumerate() {
        if !c.visible {
            continue;
        }
        let destroyed = c.stopy.is_some();
        let stopy = c.stopy.unwrap_or(footer);
        let y2 = if env.mirror {
            stopy
        } else if destroyed {
            stopy + m.half(c.height)
        } else {
            footer
        };
        let l = labels(env, ci);
        out.push(ParticipantLayout {
            index: ci,
            label: c.label.clone(),
            x: c.x,
            width: c.width,
            height: c.height,
            label_y: l.label_y,
            bottom_label_y: l.bottom_label_y,
            band: l.band,
            stack_inset: l.stack_inset,
            top: c.top,
            bottom: env.mirror.then_some(stopy),
            lifeline_x: env.center(ci),
            y1: c.top + lifeline_offset(env, ci),
            y2,
        });
    }
    out
}

/// `box` grown to hold every rectangle of the layout.
fn enclose(view: Rect, l: &SequenceLayout<'_>) -> Rect {
    let mut x1 = view.x;
    let mut y1 = view.y;
    let mut x2 = view.x + view.width;
    let mut y2 = view.y + view.height;
    let mut add = |r: Rect| {
        x1 = x1.min(r.x);
        y1 = y1.min(r.y);
        x2 = x2.max(r.x + r.width);
        y2 = y2.max(r.y + r.height);
    };
    for p in &l.participants {
        add(Rect {
            x: p.x,
            y: p.top,
            width: p.width,
            height: p.y1 - p.top,
        });
        let label = |top: f64, at: f64| Rect {
            x: p.x,
            y: top + at - p.label.height / 2.0,
            width: p.width,
            height: p.label.height,
        };
        add(label(p.top, p.label_y));
        if let Some(bottom) = p.bottom {
            add(Rect {
                x: p.x,
                y: bottom,
                width: p.width,
                height: p.height,
            });
            add(label(bottom, p.bottom_label_y.unwrap_or(p.label_y)));
        }
        add(Rect {
            x: p.lifeline_x,
            y: p.y1,
            width: 0.0,
            height: p.y2 - p.y1,
        });
    }
    for msg in &l.messages {
        if let Some(label) = &msg.label {
            add(label.rect());
        }
        let lo = msg.start_x.min(msg.stop_x);
        let far = msg.self_loop.map_or(msg.stop_x, |s| s.0);
        let hi = msg.start_x.max(msg.stop_x).max(far);
        let bottom = msg.self_loop.map_or(msg.y, |s| s.1);
        add(Rect {
            x: lo,
            y: msg.y,
            width: hi - lo,
            height: bottom - msg.y,
        });
    }
    for r in &l.boxes {
        add(r.rect);
    }
    for r in &l.notes {
        add(r.rect);
    }
    for r in &l.fragments {
        add(r.rect);
    }
    for r in &l.rects {
        add(r.rect);
    }
    for r in &l.activations {
        add(r.rect);
    }
    for f in &l.fragments {
        if let Some(t) = &f.title {
            add(t.rect());
        }
    }
    if let Some(t) = &l.title {
        add(t.rect());
    }
    Rect {
        x: x1,
        y: y1,
        width: x2 - x1,
        height: y2 - y1,
    }
}
