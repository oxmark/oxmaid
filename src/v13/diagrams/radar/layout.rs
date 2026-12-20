//! The radar custom layout. Ports `src/layout/{layout,curve,metrics,types}.ts` and
//! `src/config.ts` of `@mermaid-js/diagram-radar`.

use super::{largest_entry, RadarModel};
use crate::jsmath;
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::diagrams::chart_kit::config_range;
use crate::v13::shared::layout::{PlacedLabel, Rect, RectUnion};

const LABEL_PAD: f64 = 4.0;
const ANCHOR_THRESHOLD: f64 = 0.01;
const LEGEND_ROW: f64 = 20.0;
const LEGEND_TEXT_GAP: f64 = 4.0;
const LEGEND_FACTOR: f64 = 3.0 / 4.0;
const LEGEND_LABEL_GAP: f64 = 4.0;
const TITLE_LABEL_GAP: f64 = 4.0;
pub(super) const SLOTS: usize = 12;
const NORMAL_WEIGHT: f64 = 400.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Baseline {
    Hanging,
    Auto,
    Central,
}

/// `RadarLayoutConfig`.
struct Config {
    width: f64,
    height: f64,
    margin_top: f64,
    margin_right: f64,
    margin_bottom: f64,
    margin_left: f64,
    axis_scale_factor: f64,
    axis_label_factor: f64,
    curve_tension: f64,
}

fn config_of(ctx: &RenderContext<'_>) -> Config {
    let c = ctx.config;
    let inf = f64::INFINITY;
    let n = |key: &str, d: f64, min: f64, max: f64| {
        config_range(c, &format!("radar.{key}"), d, min, max)
    };
    Config {
        width: n("width", 600.0, 1.0, inf),
        height: n("height", 600.0, 1.0, inf),
        margin_top: n("marginTop", 50.0, 0.0, inf),
        margin_right: n("marginRight", 50.0, 0.0, inf),
        margin_bottom: n("marginBottom", 50.0, 0.0, inf),
        margin_left: n("marginLeft", 50.0, 0.0, inf),
        axis_scale_factor: n("axisScaleFactor", 1.0, 0.0, inf),
        axis_label_factor: n("axisLabelFactor", 1.05, 0.0, inf),
        curve_tension: n("curveTension", 0.17, 0.0, 1.0),
    }
}

pub(super) struct Spoke {
    pub ast: usize,
    pub end: Point,
    pub label: PlacedLabel,
}

pub(super) struct Segment {
    pub c1: Point,
    pub c2: Point,
    pub to: Point,
}

pub(super) struct CurveLayout {
    pub index: usize,
    pub slot: usize,
    pub points: Vec<Point>,
    pub segments: Vec<Segment>,
}

pub(super) struct LegendRow {
    pub index: usize,
    pub slot: usize,
    pub swatch: Rect,
    pub label: PlacedLabel,
}

pub(super) struct Ring {
    pub radius: f64,
    pub points: Vec<Point>,
}

pub(super) struct RadarLayout {
    pub center: Point,
    pub polygon: bool,
    pub rings: Vec<Ring>,
    pub spokes: Vec<Spoke>,
    pub curves: Vec<CurveLayout>,
    pub legend: Vec<LegendRow>,
    pub title: Option<PlacedLabel>,
    pub stroke_axis: f64,
    pub stroke_curve: f64,
    pub stroke_graticule: f64,
    pub font_axis: f64,
    pub font_legend: f64,
    pub font_title: f64,
    pub bounds: Rect,
}

struct Frame {
    center: Point,
    radius: f64,
    n: usize,
}

impl Frame {
    fn angle(&self, i: usize) -> f64 {
        (2.0 * std::f64::consts::PI * i as f64) / self.n as f64 - std::f64::consts::PI / 2.0
    }
    fn toward(&self, angle: f64, r: f64) -> Point {
        Point {
            x: self.center.x + r * jsmath::cos(angle),
            y: self.center.y + r * jsmath::sin(angle),
        }
    }
}

/// `closedRoundCurve`.
fn closed_round_curve(points: &[Point], tension: f64) -> Vec<Segment> {
    let n = points.len();
    let at = |i: isize| points[((i + n as isize) as usize) % n];
    (0..n as isize)
        .map(|i| {
            let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
            Segment {
                c1: Point {
                    x: p1.x + (p2.x - p0.x) * tension,
                    y: p1.y + (p2.y - p0.y) * tension,
                },
                c2: Point {
                    x: p2.x - (p3.x - p1.x) * tension,
                    y: p2.y - (p3.y - p1.y) * tension,
                },
                to: p2,
            }
        })
        .collect()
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

/// `relativeRadius`.
fn relative_radius(value: f64, min: f64, max: f64, radius: f64) -> f64 {
    if !matches!(
        max.partial_cmp(&min),
        Some(std::cmp::Ordering::Less | std::cmp::Ordering::Greater)
    ) {
        return 0.0;
    }
    let clipped = js_min(js_max(value, min), max);
    if clipped == max {
        return radius;
    }
    if clipped == min {
        return 0.0;
    }
    let share = (clipped - min) / (max - min);
    if share.is_finite() {
        radius * share
    } else {
        0.0
    }
}

fn side<T>(v: f64, positive: T, negative: T, near: T) -> T {
    if v > ANCHOR_THRESHOLD {
        positive
    } else if v < -ANCHOR_THRESHOLD {
        negative
    } else {
        near
    }
}

fn extra_lines(t: &MeasuredLabel) -> f64 {
    (t.height - t.line_height).max(0.0)
}

/// `placeAt`.
fn place_at(text: MeasuredLabel, at: Point, anchor: Anchor, baseline: Baseline) -> PlacedLabel {
    let shift = match anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => 0.5,
        Anchor::End => 1.0,
    };
    let x = at.x - shift * text.width;
    let y = match baseline {
        Baseline::Hanging => at.y,
        Baseline::Auto => at.y - text.baseline - extra_lines(&text),
        Baseline::Central => at.y - text.height / 2.0,
    };
    PlacedLabel {
        x,
        y,
        width: text.width,
        height: text.height,
        text,
    }
}

fn meets(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn add_disc(b: &mut RectUnion, c: Point, r: f64) {
    b.add(&Rect::new(c.x - r, c.y - r, 2.0 * r, 2.0 * r));
}

/// `layoutRadar`.
pub(super) fn layout(model: &RadarModel, ctx: &RenderContext<'_>) -> RadarLayout {
    let config = config_of(ctx);
    let theme = &ctx.theme;
    let family = theme.value("fontFamily");
    let font = |size: f64| FontKey {
        family: family.clone(),
        size,
        weight: NORMAL_WEIGHT,
    };
    let f_axis = font(theme.number("radarAxisLabelFontSize"));
    let f_legend = font(theme.number("radarLegendFontSize"));
    let f_title = font(theme.number("fontSize"));
    let stroke_axis = theme.number("radarAxisStrokeWidth");
    let stroke_curve = theme.number("radarCurveStrokeWidth");
    let stroke_graticule = theme.number("radarGraticuleStrokeWidth");
    let always = matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true)));
    let measure = |text: &str, f: &FontKey, markdown: bool| {
        let written = if markdown && text.len() >= 2 {
            &text[1..text.len() - 1]
        } else {
            text
        };
        let source = label_source(written, markdown, always);
        layout_label(
            &source.text,
            f,
            f64::INFINITY,
            &ctx.measurer,
            LabelOptions {
                markup: source.markup,
                ..LabelOptions::default()
            },
        )
    };
    let axis_text: Vec<MeasuredLabel> = model
        .axes
        .iter()
        .map(|a| measure(&a.label, &f_axis, a.markdown))
        .collect();
    let legend_text: Vec<MeasuredLabel> = if model.options.show_legend {
        model
            .curves
            .iter()
            .map(|c| measure(&c.head.label, &f_legend, c.head.markdown))
            .collect()
    } else {
        Vec::new()
    };
    let title_text = model.title.as_deref().map(|t| measure(t, &f_title, false));
    let frame = Frame {
        center: Point {
            x: config.margin_left + config.width / 2.0,
            y: config.margin_top + config.height / 2.0,
        },
        radius: config.width.min(config.height) / 2.0,
        n: model.axes.len(),
    };
    let center = frame.center;
    let radius = frame.radius;
    let polygon = model.options.polygon;
    let ticks = if model.options.ticks.is_finite() && model.options.ticks > 0.0 {
        model.options.ticks
    } else {
        0.0
    };
    let mut rings = Vec::new();
    if !(polygon && frame.n == 0) {
        let mut k = 1.0;
        while k <= ticks.ceil() {
            let r = (radius * k) / ticks;
            let points = if polygon {
                (0..frame.n)
                    .map(|i| frame.toward(frame.angle(i), r))
                    .collect()
            } else {
                Vec::new()
            };
            rings.push(Ring { radius: r, points });
            k += 1.0;
        }
    }
    let axis_length = radius * config.axis_scale_factor;
    let label_radius = radius * config.axis_label_factor + LABEL_PAD;
    let spokes: Vec<Spoke> = axis_text
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let angle = frame.angle(i);
            let anchor = side(
                jsmath::cos(angle),
                Anchor::Start,
                Anchor::End,
                Anchor::Middle,
            );
            let baseline = side(
                jsmath::sin(angle),
                Baseline::Hanging,
                Baseline::Auto,
                Baseline::Central,
            );
            let at = frame.toward(angle, label_radius);
            Spoke {
                ast: i,
                end: frame.toward(angle, axis_length),
                label: place_at(text, at, anchor, baseline),
            }
        })
        .collect();
    let min = model.options.min;
    let max = model
        .options
        .max
        .unwrap_or_else(|| largest_entry(&model.curves));
    let mut curves = Vec::new();
    for (index, curve) in model.curves.iter().enumerate() {
        if frame.n == 0 || curve.entries.len() != frame.n {
            continue;
        }
        let points: Vec<Point> = curve
            .entries
            .iter()
            .enumerate()
            .map(|(i, &v)| frame.toward(frame.angle(i), relative_radius(v, min, max, radius)))
            .collect();
        let segments = if polygon {
            Vec::new()
        } else {
            closed_round_curve(&points, config.curve_tension)
        };
        curves.push(CurveLayout {
            index,
            slot: index % SLOTS,
            points,
            segments,
        });
    }
    // The legend.
    let swatch = theme.number("radarLegendBoxSize");
    let axis_labels: Vec<Rect> = spokes.iter().map(|s| s.label.rect()).collect();
    let rows_at = |x: f64| -> Vec<LegendRow> {
        let mut y = center.y - LEGEND_FACTOR * (config.height / 2.0 + config.margin_top);
        legend_text
            .iter()
            .enumerate()
            .map(|(index, label)| {
                let row = LegendRow {
                    index,
                    slot: index % SLOTS,
                    swatch: Rect::new(x, y, swatch, swatch),
                    label: PlacedLabel {
                        x: x + swatch + LEGEND_TEXT_GAP,
                        y,
                        width: label.width,
                        height: label.height,
                        text: label.clone(),
                    },
                };
                y += LEGEND_ROW + extra_lines(label);
                row
            })
            .collect()
    };
    let mut x = center.x + LEGEND_FACTOR * (config.width / 2.0 + config.margin_right);
    let legend = loop {
        let rows = rows_at(x);
        let mut right = f64::NEG_INFINITY;
        for row in &rows {
            for label in &axis_labels {
                if meets(&row.swatch, label) || meets(&row.label.rect(), label) {
                    right = js_max(right, label.x + label.width);
                }
            }
        }
        if right == f64::NEG_INFINITY {
            break rows;
        }
        x = right + LEGEND_LABEL_GAP;
    };
    let title = title_text.map(|text| {
        let mut title = place_at(
            text,
            Point {
                x: center.x,
                y: 0.0,
            },
            Anchor::Middle,
            Baseline::Hanging,
        );
        // Bounded: each move goes strictly above the label it met.
        for _ in 0..=axis_labels.len() {
            let Some(hit) = axis_labels.iter().find(|l| meets(&title.rect(), l)) else {
                break;
            };
            title.y = hit.y - TITLE_LABEL_GAP - title.height;
        }
        title
    });
    let mut b = RectUnion::new();
    b.add(&Rect::new(
        0.0,
        0.0,
        config.width + config.margin_left + config.margin_right,
        config.height + config.margin_top + config.margin_bottom,
    ));
    let ring_stroke = stroke_graticule / 2.0;
    for ring in &rings {
        if ring.points.is_empty() {
            add_disc(&mut b, center, ring.radius + ring_stroke);
        } else {
            for &p in &ring.points {
                add_disc(&mut b, p, ring_stroke);
            }
        }
    }
    for s in &spokes {
        add_disc(&mut b, center, stroke_axis / 2.0);
        add_disc(&mut b, s.end, stroke_axis / 2.0);
        b.add(&s.label.rect());
    }
    for c in &curves {
        for &p in &c.points {
            add_disc(&mut b, p, stroke_curve / 2.0);
        }
        for s in &c.segments {
            add_disc(&mut b, s.c1, stroke_curve / 2.0);
            add_disc(&mut b, s.c2, stroke_curve / 2.0);
        }
    }
    for row in &legend {
        b.add(&row.swatch);
        b.add(&row.label.rect());
    }
    if let Some(t) = &title {
        b.add(&t.rect());
    }
    RadarLayout {
        center,
        polygon,
        rings,
        spokes,
        curves,
        legend,
        title,
        stroke_axis,
        stroke_curve,
        stroke_graticule,
        font_axis: f_axis.size,
        font_legend: f_legend.size,
        font_title: f_title.size,
        bounds: b.rect(),
    }
}
