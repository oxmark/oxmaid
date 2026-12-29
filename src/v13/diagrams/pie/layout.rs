//! The pie layout: slices, percentages, legend rows and title, on v12's 450 px canvas.
//! Ports `src/layout/{layout,arc,metrics}.ts` and `src/shares.ts` of `@mermaid-js/diagram-pie`.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::PieModel;
use crate::fdlibm::{cos, sin};
use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::{to_fixed, PathBuilder};
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::shared::layout::{PlacedLabel, Rect, RectUnion};

// `PIE_METRICS`.
const HEIGHT: f64 = 450.0;
const WIDTH: f64 = HEIGHT;
const MARGIN: f64 = 40.0;
const LEGEND_RECT_SIZE: f64 = 18.0;
const LEGEND_SPACING: f64 = 4.0;
const RADIUS: f64 = HEIGHT / 2.0 - MARGIN;
const SWATCH: f64 = LEGEND_RECT_SIZE;
const ROW: f64 = LEGEND_RECT_SIZE + LEGEND_SPACING;
const LEGEND_TEXT_X: f64 = LEGEND_RECT_SIZE + LEGEND_SPACING;
const LEGEND_TEXT_Y: f64 = LEGEND_RECT_SIZE - LEGEND_SPACING;
const RIGHT_LEGEND_X: f64 = 12.0 * LEGEND_RECT_SIZE;
const COLUMN_GAP: f64 = LEGEND_RECT_SIZE + LEGEND_SPACING;
const TITLE_Y: f64 = (HEIGHT - 50.0) / 2.0;
pub(super) const HIGHLIGHT_SCALE: f64 = 1.05;
const TEXT_POSITION: f64 = 0.75;
const MAX_DONUT_HOLE: f64 = 0.9;
pub(super) const COLOURS: usize = 12;
const EPSILON: f64 = 1e-12;

/// A slice as laid out.
pub(super) struct SliceLayout {
    pub ast: String,
    pub start_angle: f64,
    pub end_angle: f64,
    pub colour: usize,
    pub percent: PlacedLabel,
    pub highlighted: bool,
}

/// A legend row.
pub(super) struct LegendRow {
    pub ast: String,
    pub colour: usize,
    pub swatch: Rect,
    pub label: PlacedLabel,
}

/// `PieLayout`.
pub(super) struct PieLayout {
    pub center: (f64, f64),
    pub radius: f64,
    pub inner_radius: f64,
    pub outer_radius: f64,
    pub outer_stroke_width: f64,
    pub stroke_width: f64,
    pub slices: Vec<SliceLayout>,
    pub legend: Vec<LegendRow>,
    pub title: Option<PlacedLabel>,
    pub hover: bool,
    pub font_sizes: [f64; 3],
    pub bounds: Rect,
}

#[derive(Clone, Copy, PartialEq)]
enum Position {
    Top,
    Bottom,
    Left,
    Right,
    Center,
}

struct Options {
    text_position: f64,
    donut: f64,
    position: Position,
    highlight: String,
    hover: bool,
}

/// `optionsOf`.
fn options_of(config: &Map) -> Options {
    let text_position = config
        .num("pie.textPosition")
        .filter(|v| v.is_finite())
        .unwrap_or(TEXT_POSITION);
    let donut = config
        .num("pie.donutHole")
        .filter(|&h| h > 0.0 && h <= MAX_DONUT_HOLE)
        .unwrap_or(0.0);
    let position = match config.str("pie.legendPosition") {
        Some("top") => Position::Top,
        Some("bottom") => Position::Bottom,
        Some("left") => Position::Left,
        Some("center") => Position::Center,
        _ => Position::Right,
    };
    let highlight = config.str("pie.highlightSlice").unwrap_or("").to_string();
    Options {
        text_position,
        donut,
        position,
        hover: highlight == "hover",
        highlight,
    }
}

/// `pieSum`: the sum, scaled down by the largest value when it overflows.
pub(super) fn pie_sum(values: impl Iterator<Item = f64> + Clone) -> (f64, f64) {
    let mut sum = 0.0;
    let mut largest = 0.0;
    for v in values.clone() {
        sum += v;
        if v > largest {
            largest = v;
        }
    }
    if sum.is_finite() {
        return (1.0, sum);
    }
    (largest, values.map(|v| v / largest).sum())
}

/// `pieAngles`: d3's pie angles, unsorted, from 0.
fn pie_angles(values: &[f64]) -> Vec<(f64, f64)> {
    let sum: f64 = values.iter().filter(|&&v| v > 0.0).sum();
    let k = if sum != 0.0 { TAU / sum } else { 0.0 };
    let finite = k.is_finite();
    let mut a0 = 0.0;
    values
        .iter()
        .map(|&v| {
            let angle = if finite { v * k } else { (v / sum) * TAU };
            let a1 = a0 + if v > 0.0 { angle } else { 0.0 };
            let out = (a0, a1);
            a0 = a1;
            out
        })
        .collect()
}

/// `slicePath`: d3's arc path, without corners or padding.
#[allow(clippy::neg_cmp_op_on_partial_ord)] // a NaN radius draws nothing, as in d3.
pub(super) fn slice_path(start: f64, end: f64, inner: f64, outer: f64) -> String {
    let (r0, r1) = if outer < inner {
        (outer, inner)
    } else {
        (inner, outer)
    };
    let mut p = PathBuilder::new();
    let a0 = start - FRAC_PI_2;
    let a1 = end - FRAC_PI_2;
    let da = (a1 - a0).abs();
    let cw = a1 > a0;
    let at = |r: f64, t: f64| (r * cos(t), r * sin(t));
    if !(r1 > EPSILON) {
        return p.move_to(0.0, 0.0).done();
    }
    if da > TAU - EPSILON {
        circle(&mut p, r1, a0, cw);
        if r0 > EPSILON {
            circle(&mut p, r0, a1, !cw);
        }
        return p.close().done();
    }
    let (x01, y01) = at(r1, a0);
    let (x11, y11) = at(r1, a1);
    p.move_to(x01, y01)
        .arc_to(r1, r1, 0.0, da >= PI, cw, x11, y11);
    if r0 > EPSILON {
        let (x10, y10) = at(r0, a1);
        let (x00, y00) = at(r0, a0);
        p.line_to(x10, y10)
            .arc_to(r0, r0, 0.0, da >= PI, !cw, x00, y00);
    } else {
        p.line_to(0.0, 0.0);
    }
    p.close().done()
}

fn circle(p: &mut PathBuilder, r: f64, t: f64, sweep: bool) {
    let x = r * cos(t);
    let y = r * sin(t);
    p.move_to(x, y)
        .arc_to(r, r, 0.0, true, sweep, -x, -y)
        .arc_to(r, r, 0.0, true, sweep, x, y);
}

fn extra_lines(text: &MeasuredLabel) -> f64 {
    (text.height - text.line_height).max(0.0)
}

fn placed(text: MeasuredLabel, x: f64, baseline: f64) -> PlacedLabel {
    PlacedLabel {
        x,
        y: baseline - text.baseline,
        width: text.width,
        height: text.height,
        text,
    }
}

/// `legendColumns`: which column each row goes in, the column count and the tallest column.
fn legend_columns(pitches: &[f64], limit: f64) -> (Vec<usize>, usize, f64) {
    let mut column = Vec::with_capacity(pitches.len());
    let (mut count, mut at, mut height) = (1usize, 0.0, 0.0f64);
    for &p in pitches {
        if at > 0.0 && at + p > limit {
            count += 1;
            at = 0.0;
        }
        column.push(count - 1);
        at += p;
        height = height.max(at);
    }
    (column, count, height)
}

/// `legendPlace`: the rows' offset from the canvas centre, the pie's shift and the chart size.
fn legend_place(position: Position, total: f64, longest: f64, spread: f64) -> [f64; 6] {
    let centred = -(spread + longest) / 2.0 - LEGEND_TEXT_X;
    let side = WIDTH + MARGIN + LEGEND_TEXT_X + longest + spread;
    let middle = -total / 2.0;
    let side_y = (-RADIUS).max(middle);
    let (w, h) = (WIDTH + MARGIN, HEIGHT);
    // [rowX, rowY, shiftX, shiftY, chartWidth, chartHeight]
    match position {
        Position::Center => [centred, middle, 0.0, 0.0, w, h],
        Position::Top => [centred, -RADIUS, 0.0, total + ROW, w, h + total],
        Position::Bottom => [centred, RADIUS + ROW, 0.0, 0.0, w, h + total],
        Position::Left => [
            -RADIUS - LEGEND_TEXT_X,
            side_y,
            longest + LEGEND_TEXT_X + spread,
            0.0,
            side,
            h,
        ],
        Position::Right => [RIGHT_LEGEND_X, side_y, 0.0, 0.0, side, h],
    }
}

/// `layoutPie`.
pub(super) fn layout(model: &PieModel, ctx: &RenderContext<'_>) -> PieLayout {
    let family = ctx.theme.value("fontFamily");
    let font = |name: &str| FontKey {
        family: family.clone(),
        size: ctx.theme.number(name),
        weight: 400.0,
    };
    let (title_font, section_font, legend_font) = (
        font("pieTitleTextSize"),
        font("pieSectionTextSize"),
        font("pieLegendTextSize"),
    );
    let always = matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true)));
    let measure = |text: &str, f: &FontKey, suffix: &str, markdown: bool| {
        let written = if markdown && text.len() >= 2 {
            &text[1..text.len() - 1]
        } else {
            text
        };
        let source = label_source(written, markdown, always);
        let mut text = source.text;
        text.push_str(suffix);
        let options = LabelOptions {
            markup: source.markup,
            inline: Some(&ctx.inline),
            ..LabelOptions::default()
        };
        layout_label(&text, f, f64::INFINITY, &ctx.measurer, options)
    };

    let outer_stroke_width = ctx.theme.number("pieOuterStrokeWidth");
    let stroke_width = ctx.theme.number("pieStrokeWidth");
    let o = options_of(ctx.config);

    let sections = &model.sections;
    let mut legend_text: Vec<MeasuredLabel> = sections
        .iter()
        .map(|s| {
            let suffix = if model.show_data {
                format!(" [{}]", crate::v13::core::svg::js_number(s.value))
            } else {
                String::new()
            };
            measure(&s.label, &legend_font, &suffix, s.markdown)
        })
        .collect();
    let longest = legend_text.iter().fold(0.0f64, |m, t| m.max(t.width));
    let title = model
        .title
        .as_deref()
        .map(|t| measure(t, &title_font, "", false));

    let pitches: Vec<f64> = legend_text.iter().map(|t| ROW + extra_lines(t)).collect();
    let limit = if o.position == Position::Center {
        f64::INFINITY
    } else {
        2.0 * RADIUS
    };
    let (columns, count, columns_height) = legend_columns(&pitches, limit);
    let column_pitch = LEGEND_TEXT_X + longest + COLUMN_GAP;
    let spread = (count as f64 - 1.0) * column_pitch;

    let middle = WIDTH / 2.0;
    let [row_x, row_y, shift_x, shift_y, chart_width, chart_height] =
        legend_place(o.position, columns_height, longest, spread);
    let center = (middle + shift_x, HEIGHT / 2.0 + shift_y);

    let (unit, sum) = pie_sum(sections.iter().map(|s| s.value));
    let share = |v: f64| (v / unit / sum) * 100.0;
    let shown: Vec<usize> = (0..sections.len())
        .filter(|&i| share(sections[i].value) >= 1.0)
        .collect();
    let values: Vec<f64> = shown.iter().map(|&i| sections[i].value / unit).collect();
    let angles = pie_angles(&values);
    let text_radius = RADIUS * o.text_position;
    let slices: Vec<SliceLayout> = shown
        .iter()
        .zip(&angles)
        .map(|(&index, &(start, end))| {
            let s = &sections[index];
            let t = (start + end) / 2.0 - FRAC_PI_2;
            let anchor = (
                center.0 + cos(t) * text_radius,
                center.1 + sin(t) * text_radius,
            );
            let text = measure(
                &format!("{}%", to_fixed(share(s.value), 0)),
                &section_font,
                "",
                false,
            );
            let x = anchor.0 - text.width / 2.0;
            SliceLayout {
                ast: s.ast_id.clone(),
                start_angle: start,
                end_angle: end,
                colour: index % COLOURS,
                percent: placed(text, x, anchor.1),
                highlighted: !o.hover && !o.highlight.is_empty() && s.label == o.highlight,
            }
        })
        .collect();

    let top = HEIGHT / 2.0 + row_y;
    let mut row_top = top;
    let mut legend = Vec::with_capacity(sections.len());
    for (index, (s, text)) in sections.iter().zip(legend_text.drain(..)).enumerate() {
        let column = columns[index];
        if index == 0 || column != columns[index - 1] {
            row_top = top;
        }
        let x = middle + row_x + column as f64 * column_pitch;
        let y = row_top;
        row_top += pitches[index];
        legend.push(LegendRow {
            ast: s.ast_id.clone(),
            colour: index % COLOURS,
            swatch: Rect::new(x, y, SWATCH, SWATCH),
            label: placed(text, x + LEGEND_TEXT_X, y + LEGEND_TEXT_Y),
        });
    }

    let title_x = if count > 1 { center.0 } else { middle };
    let title_width = title.as_ref().map_or(0.0, |t| t.width);
    let title_box = title.map(|t| {
        let x = title_x - t.width / 2.0;
        let baseline = HEIGHT / 2.0 - TITLE_Y - extra_lines(&t);
        placed(t, x, baseline)
    });

    let outer_radius = RADIUS + outer_stroke_width / 2.0;
    let mut bx = RectUnion::new();
    let circle = |bx: &mut RectUnion, r: f64| {
        bx.add(&Rect::new(center.0 - r, center.1 - r, 2.0 * r, 2.0 * r));
    };
    bx.add(&Rect::new(0.0, 0.0, chart_width, chart_height));
    bx.add(&Rect::new(
        title_x - title_width / 2.0,
        0.0,
        title_width,
        0.0,
    ));
    circle(&mut bx, outer_radius + outer_stroke_width / 2.0);
    circle(&mut bx, RADIUS + stroke_width / 2.0);
    if slices.iter().any(|s| s.highlighted) {
        circle(&mut bx, (RADIUS + stroke_width / 2.0) * HIGHLIGHT_SCALE);
    }
    for s in &slices {
        bx.add(&s.percent.rect());
    }
    for r in &legend {
        bx.add(&r.swatch);
        bx.add(&r.label.rect());
    }
    if let Some(t) = &title_box {
        bx.add(&t.rect());
    }

    PieLayout {
        center,
        radius: RADIUS,
        inner_radius: o.donut * RADIUS,
        outer_radius,
        outer_stroke_width,
        stroke_width,
        slices,
        legend,
        title: title_box,
        hover: o.hover,
        font_sizes: [title_font.size, section_font.size, legend_font.size],
        bounds: bx.rect(),
    }
}
