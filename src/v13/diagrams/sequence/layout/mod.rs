//! The sequence custom layout (`layoutKind: 'custom'`): `src/layout/layout.ts`, with
//! `env.ts`, `metrics.ts`, `bounds.ts`, `columns.ts` and `types.ts`. The first pass
//! (`geometry.ts`) is in [`geometry`], the second (`rows.ts`) in [`rows`].
//!
//! Only the px profile is ported: the character-cell branches serve the text output.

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

/// `SequenceMetrics` in px: the config lengths, v12's fixed lengths (constants below) and the
/// theme's geometry lengths.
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
}

pub(crate) const MESSAGE_LEAD: f64 = 10.0;
pub(crate) const MESSAGE_RISE: f64 = 10.0;
pub(crate) const SELF_LOOP_REACH: f64 = 60.0;
pub(crate) const SELF_LOOP_DROP: f64 = 20.0;
pub(crate) const SELF_LOOP_SQUARE_DROP: f64 = 25.0;
pub(crate) const SELF_LOOP_ADVANCE: f64 = 30.0;
pub(crate) const SELF_LOOP_RESERVE: f64 = 30.0;
pub(crate) const SELF_LOOP_RISE: f64 = 10.0;
pub(crate) const LIFELINE_HALF: f64 = 1.0;
pub(crate) const ARROW_GAP: f64 = 3.0;
pub(crate) const CENTRAL_OFFSET: f64 = 4.0;
pub(crate) const CENTRAL_BIDI_OFFSET: f64 = 6.0;
pub(crate) const ACTIVATION_LEAD: f64 = 0.0;
pub(crate) const ACTIVATION_MIN: f64 = 18.0;
pub(crate) const ACTIVATION_SHORT_LEAD: f64 = 6.0;
pub(crate) const ACTIVATION_SHORT_TAIL: f64 = 12.0;
pub(crate) const ACTIVATION_RISE: f64 = 10.0;
pub(crate) const CREATE_GAP: f64 = 3.0;
pub(crate) const SYMBOL_WIDTH: f64 = 36.0;
pub(crate) const DATABASE_TEXT_MARGINS: f64 = 2.0;
pub(crate) const FIGURE_LABEL_HEIGHT: f64 = 65.0;
pub(crate) const NUMBER_RADIUS: f64 = 12.0;
pub(crate) const NUMBER_BASELINE: f64 = 4.0;
pub(crate) const NUMBER_FONT_SIZES: [f64; 3] = [12.0, 9.0, 7.0];
pub(crate) const NUMBER_LABEL_GAP: f64 = 2.0;
pub(crate) const NUMBER_SHIFT: f64 = 6.0;
pub(crate) const NUMBER_SELF_SHIFT: f64 = 10.0;
pub(crate) const NUMBER_CENTRAL_SHIFT: f64 = 5.0;
pub(crate) const NUMBER_CENTRAL_FROM_SHIFT: f64 = 7.5;
pub(crate) const NUMBER_CENTRAL_REVERSE_SHIFT: f64 = 15.0;
pub(crate) const CENTRAL_RADIUS: f64 = 5.0;
pub(crate) const CENTRAL_NUMBER_OFFSET: f64 = 16.5;
pub(crate) const ACTOR_PAD_Y: f64 = 0.0;
pub(crate) const TITLE_BAND: f64 = 40.0;
pub(crate) const BOX_LABEL_MARGINS: f64 = 8.0;
pub(crate) const STACK_OFFSET: f64 = 6.0;
pub(crate) const FIGURE_RADIUS: f64 = 22.0;
pub(crate) const GLYPH_LABEL_GAP: f64 = 6.0;
pub(crate) const LABEL_LIFELINE_GAP: f64 = 6.0;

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
    /// `sequenceMetrics(px, config.sequence, theme)`.
    pub(crate) fn of(seq: Option<&Map>, theme: &crate::v13::core::theme::Theme) -> Metrics {
        let get = |k: &str| seq.and_then(|m| m.get(k));
        let len = |k: &str, d: f64, min: f64| {
            config_number(get(k), 0.0, MAX_CONFIG).map_or(d, |v| v.max(min))
        };
        let xy = |k: &str, d: f64| Xy {
            x: len(k, d, 0.0),
            y: len(k, d, 0.0),
        };
        let themed = |name: &str| {
            let v = theme.number(name);
            if v.is_finite() && v > 0.0 {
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
            actor_margin: len("actorMargin", 50.0, 0.0),
            width: len("width", 150.0, 0.0),
            height: len("height", 65.0, 0.0),
            activation_width: len("activationWidth", 10.0, 1.0),
            wrap_padding: len("wrapPadding", 10.0, 0.0),
            label_box_width: len("labelBoxWidth", 50.0, 0.0),
            label_box_height: len("labelBoxHeight", 20.0, 0.0),
            diagram_margin_x: len("diagramMarginX", 50.0, 0.0),
            diagram_margin_y: len("diagramMarginY", 10.0, 0.0),
            bottom_margin_adj: len("bottomMarginAdj", 1.0, 0.0),
            box_margin: xy("boxMargin", 10.0),
            box_text_margin: xy("boxTextMargin", 5.0),
            note_margin: xy("noteMargin", 10.0),
        }
    }

    /// What wrapped text fits: `width`.
    pub(crate) fn wrap_width(&self) -> f64 {
        self.width
    }
}

/// `half` as a free function, as the TypeScript's `m.half`.
pub(crate) fn half(v: f64) -> f64 {
    v / 2.0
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
            m: Metrics::of(seq, &ctx.theme),
            fonts: fonts_of(ctx),
            seq,
            auto_wrap: ctx.config.at("wrap") == Some(&Value::Bool(true))
                || flag("wrap") == Some(true),
            mirror: flag("mirrorActors") != Some(false),
            right_angles: flag("rightAngles") == Some(true),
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
        brackets: bool,
    ) -> MeasuredLabel {
        let source = label_source(text, false, self.always_markdown);
        let read = if brackets {
            format!("[{}]", source.text)
        } else {
            source.text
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
                inline: None,
            },
        )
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
        col.x + half(col.width)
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
pub(crate) fn align_x(align: Option<&Value>, lo: f64, hi: f64, w: f64, pad: f64) -> f64 {
    match align.and_then(Value::as_str) {
        Some("left") => lo + pad,
        Some("right") => hi - pad - w,
        _ => lo + half(hi - lo - w),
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
    m.glyph_band + GLYPH_LABEL_GAP + text + LABEL_LIFELINE_GAP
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
            false,
        );
        let width = m.width.max(label.width + 2.0 * m.wrap_padding);
        let stack = if m.glyph_band > 0.0 {
            band_stack(m, label.height)
        } else {
            0.0
        };
        let height = m.height.max(label.height + 2.0 * ACTOR_PAD_Y).max(stack);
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
    let w = env.measure(text, font, max, false, false).width + 2.0 * m.wrap_padding;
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
            super::Placement::Over => {
                if let Some(p) = prev(ti) {
                    out.push((p, half(w)));
                }
                if next(ti).is_some() {
                    out.push((fi, half(w)));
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
        out.push((fi, half(w)));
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
    let am = env.m.actor_margin;
    for (i, w) in widths.into_iter().enumerate() {
        let Some(w) = w else { continue };
        let next = env.columns.get(i + 1).map_or(0.0, |n| half(n.width));
        let c = &mut env.columns[i];
        let need = w + am - half(c.width) - next;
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
        total += BOX_LABEL_MARGINS * m.box_margin.x - 2.0 * m.box_text_margin.x;
        let wrap = b.wrap.unwrap_or(env.auto_wrap);
        let max = if wrap {
            total - 2.0 * m.wrap_padding
        } else {
            f64::INFINITY
        };
        let text = env.measure(&b.label, &env.fonts.message, max, false, false);
        out.label_height = out.label_height.max(text.height);
        let min = total.max(text.width + 2.0 * m.wrap_padding);
        out.margins[bi] = m.box_text_margin.x + 0f64.max(half(min - total));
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
fn place_columns(env: &mut Env<'_>, sizes: &BoxSizes, b: &mut Bounds) -> Vec<BoxGeom> {
    let bmx = env.m.box_margin.x;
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
                prev_margin += bmx + sizes.margins[out[pb].index];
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
                prev_margin += sizes.margins[bi];
                Some(out.len() - 1)
            }
            (_, Some(g)) => {
                if Some(g) != prev_box {
                    prev_margin += sizes.margins[out[g].index];
                }
                Some(g)
            }
            _ => None,
        };
        let c = &mut env.columns[ci];
        if p.created_by.is_some() {
            prev_margin += half(c.width);
        }
        c.x = prev_width + prev_margin;
        c.top = b.y;
        b.insert(c.x, 0.0, c.x + c.width, c.height);
        prev_width += c.width + prev_margin;
        if let Some(g) = g {
            out[g].width = prev_width + sizes.margins[out[g].index] - out[g].x;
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
        let inset = if neo { STACK_OFFSET } else { 0.0 };
        out.label_y = STACK_OFFSET + half(c.height - inset);
        if neo {
            out.stack_inset = Some(inset);
        }
        return out;
    }
    if !neo {
        let row = if kind == ParticipantKind::Actor && FIGURE_LABEL_HEIGHT > 0.0 {
            FIGURE_LABEL_HEIGHT
        } else {
            c.height
        };
        out.label_y = symbol_label_top(kind) + half(row);
        return out;
    }
    if !is_glyph(kind) {
        out.label_y = half(c.height);
        return out;
    }
    let text = c.label.height;
    let band = GlyphBand {
        height: m.glyph_band,
        top: c.height - LABEL_LIFELINE_GAP - text - GLYPH_LABEL_GAP,
        bottom: LABEL_LIFELINE_GAP + m.glyph_band,
    };
    out.label_y = c.height - LABEL_LIFELINE_GAP - half(text);
    out.bottom_label_y = Some(band.bottom + GLYPH_LABEL_GAP + half(text));
    out.band = Some(band);
    out
}

/// `layoutSequence` in px.
pub(crate) fn layout<'a>(
    model: &'a SequenceModel,
    ctx: &'a RenderContext<'a>,
) -> SequenceLayout<'a> {
    let mut env = Env::new(model, ctx);
    env.columns = measure_columns(&env);
    actor_margins(&mut env);
    let sizes = box_sizes(&env);
    let m = env.m.clone();
    let mut b = Bounds::new(Xy {
        x: m.box_margin.x,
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
    let boxes = place_columns(&mut env, &sizes, &mut b);
    let row_height = env.columns.first().map_or(m.height, |c| c.height);
    let mut first = row_height;
    for (ci, c) in env.columns.iter().enumerate() {
        if c.visible && model.participants[ci].created_by.is_none() {
            first = first.max(labels(&env, ci).label_y + half(c.label.height));
        }
    }
    b.bump(first);

    let geometry = geometry::geometry_of(&model.statements, &env);
    let mut rows = rows::Rows::new(&mut env, geometry, &mut b);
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
            let pad = 2.0 * m.box_margin.x;
            let y = -half(m.box_margin.y);
            let label_y = m.box_text_margin.y + half(sizes.label_height);
            let label = sizes.labels[g.index]
                .as_ref()
                .filter(|t| !t.lines.is_empty())
                .map(|t| {
                    Placed::new(
                        t.clone(),
                        g.x + half(g.width - t.width),
                        label_y - half(t.height),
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
        let text = env.measure(t, &env.fonts.title, f64::INFINITY, false, false);
        let sx = b.data.startx.unwrap_or(0.0);
        let ex = b.data.stopx.unwrap_or(0.0);
        let top = b.data.starty.unwrap_or(0.0) - m.diagram_margin_y - TITLE_BAND;
        let w = text.width;
        let h = text.height;
        out.title = Some(Placed::new(
            text,
            sx + half(ex - sx - w),
            top + half(TITLE_BAND - h),
        ));
        band = TITLE_BAND;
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
            stopy + half(c.height)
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
