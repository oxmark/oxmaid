//! The packet custom layout. Ports `src/layout/{layout,metrics,types}.ts` and
//! `src/label-source.ts` of `@mermaid-js/diagram-packet`.

use super::{packet_config, PacketConfig, PacketModel, PacketPiece};
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::{
    label_source, layout_label, FontKey, LabelOptions, LabelSource, MeasuredLabel, Measurer, Run,
};
use crate::v13::shared::layout::{Rect, RectUnion};
use crate::v13::shared::text::truncate_line_with_ellipsis;

/// `PACKET_METRICS`.
const MARGIN: f64 = 1.0;
const BITS_PADDING: f64 = 10.0;
const BIT_NUMBER_GAP: f64 = 2.0;
const BIT_NUMBER_SPACE: f64 = 2.0;
const NORMAL_WEIGHT: f64 = 400.0;
const FIT_STEPS: usize = 4;

/// `PlacedLabel` with its font.
#[derive(Debug, Clone)]
pub(super) struct Placed {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: MeasuredLabel,
    pub font_size: f64,
    pub full_text: Option<String>,
}

impl Placed {
    pub(super) fn centre_x(&self) -> f64 {
        self.x + self.width / 2.0
    }
    pub(super) fn centre_y(&self) -> f64 {
        self.y + self.height / 2.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Start,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Anchor {
    Start,
    Middle,
    End,
}

impl Anchor {
    pub(super) fn name(self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        }
    }
    fn share(self) -> f64 {
        match self {
            Anchor::Start => 0.0,
            Anchor::Middle => 0.5,
            Anchor::End => 1.0,
        }
    }
}

/// `BitNumber`.
#[derive(Debug, Clone)]
pub(super) struct BitNumber {
    pub text: String,
    pub role: Role,
    pub x: f64,
    pub y: f64,
    pub anchor: Anchor,
    pub bx: Rect,
}

/// `PacketPieceLayout`.
#[derive(Debug, Clone)]
pub(super) struct PieceLayout {
    pub field: usize,
    pub first: bool,
    pub bx: Rect,
    pub label: Placed,
    pub bit_numbers: Vec<BitNumber>,
}

/// `PacketLayout`.
pub(super) struct PacketLayout {
    pub rows: Vec<Vec<PieceLayout>>,
    pub title: Option<Placed>,
    pub stroke_width: f64,
    pub byte_size: f64,
    pub bounds: Rect,
}

/// `packetLabelSource`.
fn source_of(label: &str, markdown: bool, always: bool) -> LabelSource {
    if markdown && label.len() >= 2 {
        label_source(&label[1..label.len() - 1], true, always)
    } else {
        label_source(label, false, always)
    }
}

struct Fitted {
    text: MeasuredLabel,
    size: f64,
    full_text: Option<String>,
}

/// `plainText`.
fn plain_text(label: &MeasuredLabel) -> String {
    let lines: Vec<String> = label
        .lines
        .iter()
        .map(|l| l.iter().map(|r| r.text.as_str()).collect())
        .collect();
    lines.join("\n")
}

/// `truncateLabel`.
fn truncate_label(
    label: &MeasuredLabel,
    max_width: f64,
    font: &FontKey,
    measurer: &Measurer,
) -> MeasuredLabel {
    let mut lines: Vec<Vec<Run>> = Vec::new();
    let mut widths = Vec::new();
    let mut indents = Vec::new();
    for (i, line) in label.lines.iter().enumerate() {
        let indent = label.indents.get(i).copied().unwrap_or(0.0);
        let width = label.widths[i];
        if width <= max_width {
            lines.push(line.clone());
            widths.push(width);
            indents.push(indent);
            continue;
        }
        let (runs, cut) =
            truncate_line_with_ellipsis(line, max_width - indent, font, measurer, true);
        if runs.is_empty() {
            widths.push(0.0);
            indents.push(0.0);
        } else {
            widths.push(indent + cut);
            indents.push(indent);
        }
        lines.push(runs);
    }
    if lines.iter().all(|l| l.is_empty()) {
        return MeasuredLabel {
            lines: Vec::new(),
            indents: Vec::new(),
            widths: Vec::new(),
            width: 0.0,
            height: 0.0,
            line_height: label.line_height,
            baseline: label.baseline,
            left: label.left,
            baselines: None,
        };
    }
    let width = widths.iter().fold(0.0f64, |m, &w| m.max(w));
    MeasuredLabel {
        lines,
        indents,
        widths,
        width,
        ..label.clone()
    }
}

/// `crowdedLoser`: the index (0 for `a`, 1 for `b`) of the number not drawn.
fn crowded_loser(left: &BitNumber, right: &BitNumber) -> bool {
    if left.role == Role::End {
        return false;
    }
    if right.role == Role::End {
        return true;
    }
    let one_bit = |n: &BitNumber| n.anchor == Anchor::Middle;
    !(one_bit(left) && !one_bit(right))
}

/// `dropCrowdedNumbers`.
fn drop_crowded_numbers(pieces: &mut [PieceLayout]) {
    // (piece, number) of each bit number, sorted by box x (stable).
    let mut all: Vec<(usize, usize)> = pieces
        .iter()
        .enumerate()
        .flat_map(|(p, piece)| (0..piece.bit_numbers.len()).map(move |n| (p, n)))
        .collect();
    let get = |pieces: &[PieceLayout], (p, n): (usize, usize)| pieces[p].bit_numbers[n].bx;
    all.sort_by(|&a, &b| {
        get(pieces, a)
            .x
            .partial_cmp(&get(pieces, b).x)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut dropped = vec![false; all.len()];
    for i in 0..all.len() {
        let a = get(pieces, all[i]);
        let reach = a.x + a.width + BIT_NUMBER_SPACE;
        let mut j = i + 1;
        while j < all.len() && get(pieces, all[j]).x < reach {
            if dropped[i] {
                break;
            }
            if !dropped[j] {
                let (an, bn) = (all[i], all[j]);
                let right = crowded_loser(
                    &pieces[an.0].bit_numbers[an.1],
                    &pieces[bn.0].bit_numbers[bn.1],
                );
                dropped[if right { j } else { i }] = true;
            }
            j += 1;
        }
    }
    if !dropped.iter().any(|&d| d) {
        return;
    }
    let mut gone: Vec<(usize, usize)> = all
        .iter()
        .zip(&dropped)
        .filter(|(_, &d)| d)
        .map(|(&k, _)| k)
        .collect();
    gone.sort_unstable_by(|a, b| b.cmp(a));
    for (p, n) in gone {
        pieces[p].bit_numbers.remove(n);
    }
}

/// `layoutPacket`.
pub(super) fn layout(model: &PacketModel, ctx: &RenderContext<'_>) -> PacketLayout {
    let checked: PacketConfig = packet_config(ctx.config);
    let bits_per_row = model.bits_per_row;
    let PacketConfig {
        row_height,
        bit_width,
        padding_x,
        show_bits,
        descending,
        ..
    } = checked;
    let p_y = checked.padding_y + if show_bits { BITS_PADDING } else { 0.0 };
    let pitch = row_height + p_y;
    let family = ctx.theme.value("fontFamily");
    let font = |size: f64| FontKey {
        family: family.clone(),
        size,
        weight: NORMAL_WEIGHT,
    };
    let label_font = font(ctx.theme.number("packetLabelFontSize"));
    let byte_font = font(ctx.theme.number("packetByteFontSize"));
    let title_font = font(ctx.theme.number("packetTitleFontSize"));
    let stroke_width = ctx.theme.number("packetBlockStrokeWidth");
    let always = matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true)));
    let measurer = &ctx.measurer;
    let measure = |source: &LabelSource, f: &FontKey| {
        layout_label(
            &source.text,
            f,
            f64::INFINITY,
            measurer,
            LabelOptions {
                markup: source.markup,
                inline: Some(&ctx.inline),
                ..LabelOptions::default()
            },
        )
    };
    let sources: Vec<LabelSource> = model
        .fields
        .iter()
        .map(|f| source_of(&f.label, f.markdown, always))
        .collect();
    let metrics = measurer.metrics(&byte_font);
    let (ascent, descent) = (metrics.ascent, metrics.descent);

    let fitted = |source: &LabelSource, width: f64| -> Fitted {
        let mut f = label_font.clone();
        let mut t = measure(source, &f);
        let min = label_font.size.min(byte_font.size);
        let mut i = 1;
        while t.width > width && f.size > min {
            let scaled = f.size * (width.max(0.0) / t.width);
            f = font(if i < FIT_STEPS { min.max(scaled) } else { min });
            t = measure(source, &f);
            i += 1;
        }
        if t.width <= width {
            return Fitted {
                text: t,
                size: f.size,
                full_text: None,
            };
        }
        Fitted {
            text: truncate_label(&t, width, &f, measurer),
            size: f.size,
            full_text: Some(plain_text(&t)),
        }
    };
    let bit_number = |bit: f64, role: Role, x: f64, y: f64, anchor: Anchor| {
        let text = crate::v13::core::svg::js_number(bit);
        let w = measurer.width(&text, &byte_font, 0);
        let left = x - w * anchor.share();
        BitNumber {
            text,
            role,
            x,
            y,
            anchor,
            bx: Rect::new(left, y - ascent, w, ascent + descent),
        }
    };
    let width_of = |p: &PacketPiece| ((p.end - p.start + 1.0) * bit_width - padding_x).max(0.0);
    let mut first_piece = vec![false; model.fields.len()];
    let mut grown = 0.0;
    let mut rows: Vec<(f64, f64, Vec<PieceLayout>)> = Vec::with_capacity(model.rows.len());
    for (r, pieces) in model.rows.iter().enumerate() {
        let y = r as f64 * pitch + p_y + grown;
        let labels: Vec<Fitted> = pieces
            .iter()
            .map(|p| fitted(&sources[p.field], width_of(p)))
            .collect();
        let height = labels.iter().fold(row_height, |h, l| h.max(l.text.height));
        grown += height - row_height;
        let mut placed: Vec<PieceLayout> = Vec::with_capacity(pieces.len());
        for (p, label) in pieces.iter().zip(labels) {
            let bits = p.end - p.start + 1.0;
            let first = p.start % bits_per_row;
            let column = if descending {
                bits_per_row - first - bits
            } else {
                first
            };
            let x = column * bit_width + MARGIN;
            let width = width_of(p);
            let bx = Rect::new(x, y, width, height);
            let cx = x + width / 2.0;
            let cy = y + height / 2.0;
            let lw = label.text.width;
            let lh = label.text.height;
            let label = Placed {
                x: cx - lw / 2.0,
                y: cy - lh / 2.0,
                width: lw,
                height: lh,
                text: label.text,
                font_size: label.size,
                full_text: label.full_text,
            };
            let mut bit_numbers = Vec::new();
            if show_bits {
                let ny = y - BIT_NUMBER_GAP;
                let (leading, trailing) = if descending {
                    (p.end, p.start)
                } else {
                    (p.start, p.end)
                };
                if bits == 1.0 {
                    bit_numbers.push(bit_number(leading, Role::Start, cx, ny, Anchor::Middle));
                } else {
                    bit_numbers.push(bit_number(leading, Role::Start, x, ny, Anchor::Start));
                    bit_numbers.push(bit_number(trailing, Role::End, x + width, ny, Anchor::End));
                }
            }
            let is_first = !first_piece[p.field];
            first_piece[p.field] = true;
            placed.push(PieceLayout {
                field: p.field,
                first: is_first,
                bx,
                label,
                bit_numbers,
            });
        }
        drop_crowded_numbers(&mut placed);
        rows.push((y, height, placed));
    }
    let width = bit_width * bits_per_row + 2.0 * MARGIN;
    let height = pitch * (rows.len() as f64 + 1.0)
        - if model.title.is_some() {
            0.0
        } else {
            row_height
        }
        + grown;
    let title = model.title.as_deref().map(|t| {
        let text = measure(&label_source(t, false, always), &title_font);
        let bottom = rows.last().map_or(f64::NEG_INFINITY, |(y, h, _)| y + h);
        let y = (height - pitch / 2.0 - text.line_height / 2.0).max(bottom);
        Placed {
            x: width / 2.0 - text.width / 2.0,
            y,
            width: text.width,
            height: text.height,
            text,
            font_size: title_font.size,
            full_text: None,
        }
    });
    let mut b = RectUnion::new();
    b.add(&Rect::new(0.0, 0.0, width, height));
    let half = stroke_width / 2.0;
    for (_, _, pieces) in &rows {
        for p in pieces {
            let r = p.bx;
            b.add(&Rect::new(
                r.x - half,
                r.y - half,
                r.width + stroke_width,
                r.height + stroke_width,
            ));
            b.add(&Rect::new(
                p.label.x,
                p.label.y,
                p.label.width,
                p.label.height,
            ));
            for n in &p.bit_numbers {
                b.add(&n.bx);
            }
        }
    }
    if let Some(t) = &title {
        b.add(&Rect::new(t.x, t.y, t.width, t.height));
    }
    PacketLayout {
        rows: rows.into_iter().map(|(_, _, p)| p).collect(),
        title,
        stroke_width,
        byte_size: byte_font.size,
        bounds: b.rect(),
    }
}
