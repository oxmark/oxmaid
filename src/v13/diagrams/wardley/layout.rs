//! The Wardley layout: the frame, the stages, the pipelines, the links, the trends, the nodes,
//! the annotations, the notes and the accelerators. Ports `src/layout/{layout,geometry,
//! metrics}.ts` and `src/config.ts` of `@mermaid-js/diagram-wardley`.

use std::collections::HashMap;
use std::f64::consts::{PI, SQRT_2};

use super::{Flow, Label, NodeClass, Strategy, WardleyModel};
use crate::jsmath::{atan2, cos, hypot, sin};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::{
    label_source, layout_label, FontKey, LabelOptions, Markup, MeasuredLabel,
};
use crate::v13::diagrams::charts_common::{config_range, js_max, js_min, truthy};
use crate::v13::shared::layout::{Rect, RectUnion};

pub(super) const BOLD: f64 = 700.0;
const NORMAL: f64 = 400.0;
const HALF_TURN: f64 = 180.0;
const STAGES: [&str; 4] = ["Genesis", "Custom Built", "Product", "Commodity"];

// `WARDLEY_METRICS`.
pub(super) const AXIS_STROKE: f64 = 1.0;
pub(super) const STAGE_STROKE: f64 = 1.0;
pub(super) const GRID_STROKE: f64 = 1.0;
const GRID_DIVISIONS: usize = 4;
const PIPE_PAD: f64 = 15.0;
const PIPE_HEIGHT_FACTOR: f64 = 4.0;
pub(super) const PIPE_STROKE: f64 = 1.5;
const PIPE_SQUARE: f64 = 1.6;
const PIPE_LIFT: f64 = 1.0 / 6.0;
pub(super) const PIPE_JOIN_STROKE: f64 = 1.0;
pub(super) const LINK_STROKE: f64 = 1.0;
const LINK_LABEL_OFFSET: f64 = 8.0;
const LINK_FLIP: f64 = 90.0;
pub(super) const TREND_STROKE: f64 = 1.0;
const TREND_GAP: f64 = 2.0;
const HEAD_LINK: f64 = 5.0;
const HEAD_TREND: f64 = 6.0;
const HEAD_TIP: f64 = 0.1;
const HEAD_BASE: f64 = 0.9;
pub(super) const NODE_STROKE: f64 = 1.0;
const OVERLAY_FACTOR: f64 = 2.0;
const DOT_FACTOR: f64 = 0.7;
const SPREAD_FACTOR: f64 = 1.2;
const SPREAD_ANGLE: f64 = PI / 6.0;
pub(super) const DOT_STROKE: f64 = 2.0;
const INERTIA_WIDTH: f64 = 6.0;
const INERTIA_GAP: f64 = 15.0;
const INERTIA_STRATEGY_GAP: f64 = 10.0;
const STRATEGY_SHIFT: f64 = 10.0;
const ANCHOR_LIFT: f64 = 3.0;
const ANNOTATION_RADIUS: f64 = 10.0;
pub(super) const ANNOTATION_STROKE: f64 = 1.5;
const ANNOTATION_LINE: f64 = 16.0;
const ANNOTATION_PADDING: f64 = 10.0;
const ANNOTATION_EXTRA: f64 = 105.0;
pub(super) const ANNOTATION_BOX_STROKE: f64 = 1.5;
const ACC_WIDTH: f64 = 60.0;
const ACC_HEIGHT: f64 = 30.0;
const ACC_HEAD: f64 = 20.0;
const ACC_FLARE: f64 = 8.0;
pub(super) const ACC_STROKE: f64 = 1.0;
const ACC_LABEL_GAP: f64 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Point {
    pub x: f64,
    pub y: f64,
}

const fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}

pub(super) type Segment = (Point, Point);
pub(super) type Triangle = [Point; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Anchor {
    Start,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Baseline {
    Auto,
    Middle,
    Central,
}

/// `PlacedText`.
pub(super) struct PlacedText {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: String,
    pub label: MeasuredLabel,
    pub markup: Markup,
    pub font: FontKey,
    pub at: Point,
    pub anchor: Anchor,
    pub baseline: Baseline,
    pub rotate: f64,
}

pub(super) struct Stage {
    pub start: f64,
    pub end: f64,
    pub label: PlacedText,
    pub divider: Option<Segment>,
}

pub(super) struct PipelineLayout {
    pub ast: String,
    pub bx: Rect,
    pub joins: Vec<Segment>,
}

pub(super) struct LinkLayout {
    pub ast: String,
    pub from: Point,
    pub to: Point,
    pub dashed: bool,
    pub heads: [Option<Triangle>; 2],
    pub label: Option<PlacedText>,
}

pub(super) struct TrendLayout {
    pub ast: String,
    pub from: Point,
    pub to: Point,
    pub head: Triangle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Glyph {
    Circle,
    Square,
    None,
}

pub(super) struct NodeLayout {
    pub ast: String,
    pub class: NodeClass,
    pub point: Point,
    pub glyph: Glyph,
    pub radius: f64,
    pub label: PlacedText,
    pub overlay: Option<(Strategy, f64)>,
    pub market: Option<([Point; 3], f64)>,
    pub inertia: Option<(Segment, f64)>,
}

pub(super) struct AnnotationLayout {
    pub ast: String,
    pub point: Point,
    pub radius: f64,
    pub label: PlacedText,
}

pub(super) struct AnnotationsBox {
    pub ast: String,
    pub bx: Rect,
    pub lines: Vec<PlacedText>,
}

pub(super) struct NoteLayout {
    pub ast: String,
    pub label: PlacedText,
}

pub(super) struct AcceleratorLayout {
    pub ast: String,
    pub outline: [Point; 7],
    pub label: PlacedText,
}

/// `WardleyLayout`.
pub(super) struct WardleyLayout {
    pub title: Option<PlacedText>,
    pub axis_x: Segment,
    pub axis_y: Segment,
    pub x_label: PlacedText,
    pub y_label: PlacedText,
    /// The chart's left edge and width.
    pub chart: (f64, f64),
    pub stages: Vec<Stage>,
    pub grid: Vec<Segment>,
    pub pipelines: Vec<PipelineLayout>,
    pub links: Vec<LinkLayout>,
    pub trends: Vec<TrendLayout>,
    pub nodes: Vec<NodeLayout>,
    pub annotations: Vec<AnnotationLayout>,
    pub annotations_box: Option<AnnotationsBox>,
    pub notes: Vec<NoteLayout>,
    pub accelerators: Vec<AcceleratorLayout>,
    pub deaccelerators: Vec<AcceleratorLayout>,
    pub bounds: Rect,
}

/// `WardleyLayoutConfig`.
struct Config {
    width: f64,
    height: f64,
    padding: f64,
    node_radius: f64,
    node_label_offset: f64,
    axis_font_size: f64,
    label_font_size: f64,
    show_grid: bool,
}

/// `wardleyLayoutConfig` (its warnings are not reported).
fn config_of(ctx: &RenderContext<'_>, size: Option<(f64, f64)>) -> Config {
    let c = ctx.config;
    let len = |key: &str, fallback: f64, min: f64| {
        config_range(
            c,
            &format!("wardley-beta.{key}"),
            fallback,
            min,
            f64::INFINITY,
        )
    };
    let mut width = len("width", 900.0, 1.0);
    let mut height = len("height", 600.0, 1.0);
    if let Some((w, h)) = size {
        if w >= 1.0 {
            width = w;
        }
        if h >= 1.0 {
            height = h;
        }
    }
    let padding = len("padding", 48.0, 0.0);
    let fits = |p: f64| p * 2.0 < js_min(width, height);
    let padding = if fits(padding) {
        padding
    } else if fits(48.0) {
        48.0
    } else {
        0.0
    };
    Config {
        width,
        height,
        padding,
        node_radius: len("nodeRadius", 6.0, f64::from_bits(1)),
        node_label_offset: len("nodeLabelOffset", 8.0, 0.0),
        axis_font_size: len("axisFontSize", 12.0, 0.0),
        label_font_size: len("labelFontSize", 10.0, 0.0),
        show_grid: match c.at("wardley-beta.showGrid") {
            None => false,
            Some(v) => truthy(v),
        },
    }
}

struct Fonts {
    title: FontKey,
    axis: FontKey,
    stage: FontKey,
    node: FontKey,
    anchor: FontKey,
    link: FontKey,
    annotation_number: FontKey,
    annotation: FontKey,
    note: FontKey,
    accelerator: FontKey,
}

/// The text to place: a plain string or a model label.
enum Text<'a> {
    Plain(&'a str),
    Label(&'a Label),
}

struct Typesetter<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    always: bool,
}

impl Typesetter<'_, '_> {
    fn place(
        &self,
        text: Text<'_>,
        font: &FontKey,
        at: Point,
        anchor: Anchor,
        baseline: Baseline,
        rotate: f64,
    ) -> PlacedText {
        let (source, markup) = match text {
            Text::Plain(t) => (t.to_string(), Markup::Plain),
            Text::Label(l) => {
                let s = label_source(&l.text, l.markdown, self.always);
                (s.text, s.markup)
            }
        };
        let label = layout_label(
            &source,
            font,
            f64::INFINITY,
            &self.ctx.measurer,
            LabelOptions {
                markup,
                inline: Some(&self.ctx.inline),
                ..LabelOptions::default()
            },
        );
        let (width, line_height, ascent) = (label.width, label.line_height, label.baseline);
        let shift = if anchor == Anchor::Middle { 0.5 } else { 0.0 };
        let mut joined = String::new();
        for (i, line) in label.lines.iter().enumerate() {
            if i > 0 {
                joined.push('\n');
            }
            for r in line {
                joined.push_str(&r.text);
            }
        }
        PlacedText {
            x: at.x - shift * width,
            y: if baseline == Baseline::Auto {
                at.y - ascent
            } else {
                at.y - line_height / 2.0
            },
            width,
            height: js_max(label.height, line_height),
            text: joined,
            markup,
            font: font.clone(),
            label,
            at,
            anchor,
            baseline,
            rotate,
        }
    }
}

/// `head`.
fn head(at: Point, dir: Point, size: f64) -> Triangle {
    let tip = pt(
        at.x + dir.x * HEAD_TIP * size,
        at.y + dir.y * HEAD_TIP * size,
    );
    let base = pt(
        at.x - dir.x * HEAD_BASE * size,
        at.y - dir.y * HEAD_BASE * size,
    );
    let half = size / 2.0;
    let normal = pt(-dir.y * half, dir.x * half);
    [
        pt(base.x + normal.x, base.y + normal.y),
        tip,
        pt(base.x - normal.x, base.y - normal.y),
    ]
}

/// `layoutWardley`.
pub(super) fn layout(model: &WardleyModel, ctx: &RenderContext<'_>) -> WardleyLayout {
    let config = config_of(ctx, model.size);
    let (width, height, padding) = (config.width, config.height, config.padding);
    let chart_width = width - padding * 2.0;
    let chart_height = height - padding * 2.0;
    let fx = |v: f64| padding + (v / 100.0) * chart_width;
    let fy = |v: f64| height - padding - (v / 100.0) * chart_height;
    let family = ctx.theme.value("fontFamily");
    let font = |size: f64, weight: f64| FontKey {
        family: family.clone(),
        size: js_max(0.0, size),
        weight,
    };
    let fonts = Fonts {
        title: font(config.axis_font_size * 1.05, BOLD),
        axis: font(config.axis_font_size, BOLD),
        stage: font(config.axis_font_size - 2.0, NORMAL),
        node: font(config.label_font_size, NORMAL),
        anchor: font(config.label_font_size, BOLD),
        link: font(config.label_font_size, NORMAL),
        annotation_number: font(10.0, BOLD),
        annotation: font(11.0, NORMAL),
        note: font(11.0, BOLD),
        accelerator: font(10.0, BOLD),
    };
    let ty = Typesetter {
        ctx,
        always: matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true))),
    };

    let title = model.drawn_title.as_ref().map(|t| {
        ty.place(
            Text::Label(t),
            &fonts.title,
            pt(width / 2.0, padding * 0.5),
            Anchor::Middle,
            Baseline::Middle,
            0.0,
        )
    });
    let axis_x = (
        pt(padding, height - padding),
        pt(width - padding, height - padding),
    );
    let axis_y = (pt(padding, padding), pt(padding, height - padding));
    let x_label = ty.place(
        Text::Plain("Evolution"),
        &fonts.axis,
        pt(padding + chart_width / 2.0, height - padding * 0.25),
        Anchor::Middle,
        Baseline::Auto,
        0.0,
    );
    let y_label = ty.place(
        Text::Plain("Visibility"),
        &fonts.axis,
        pt(padding * (1.0 / 3.0), padding + chart_height / 2.0),
        Anchor::Middle,
        Baseline::Auto,
        -90.0,
    );

    // `stagesOf`.
    let evolution = model.evolution.as_ref().filter(|e| !e.stages.is_empty());
    let names: Vec<&str> = match evolution {
        Some(e) => e.stages.iter().map(String::as_str).collect(),
        None => STAGES.to_vec(),
    };
    let mut spans: Vec<(f64, f64)> = Vec::new();
    match model.evolution.as_ref() {
        Some(e) if e.boundaries.len() == names.len() => {
            let mut previous = 0.0;
            for &b in &e.boundaries {
                let c = js_min(1.0, js_max(0.0, b));
                spans.push((previous, c));
                previous = c;
            }
        }
        _ => {
            let share = 1.0 / names.len() as f64;
            for i in 0..names.len() {
                spans.push((i as f64 * share, (i + 1) as f64 * share));
            }
        }
    }
    let label_y = height - padding / 1.5;
    let stages: Vec<Stage> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let (from, to) = spans[i];
            let start = padding + from * chart_width;
            let end = padding + to * chart_width;
            let text = match model.evolution.as_ref().and_then(|e| e.drawn.get(i)) {
                Some(l) => Text::Label(l),
                None => Text::Plain(name),
            };
            let label = ty.place(
                text,
                &fonts.stage,
                pt((start + end) / 2.0, label_y),
                Anchor::Middle,
                Baseline::Auto,
                0.0,
            );
            Stage {
                start,
                end,
                label,
                divider: (i > 0).then(|| (pt(start, padding), pt(start, height - padding))),
            }
        })
        .collect();

    let mut grid = Vec::new();
    if config.show_grid {
        for i in 1..GRID_DIVISIONS {
            let ratio = i as f64 / GRID_DIVISIONS as f64;
            let x = padding + chart_width * ratio;
            let y = height - padding - chart_height * ratio;
            grid.push((pt(x, padding), pt(x, height - padding)));
            grid.push((pt(padding, y), pt(width - padding, y)));
        }
    }

    let square = config.node_radius * PIPE_SQUARE;
    let by_id: HashMap<&str, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let mut positions: HashMap<&str, Point> = model
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), pt(fx(n.x), fy(n.y))))
        .collect();

    // `pipelinesOf`.
    let mut pipelines = Vec::new();
    for p in &model.pipelines {
        let children: Vec<(Point, f64)> = p
            .components
            .iter()
            .filter_map(|id| {
                let pos = positions.get(id.as_str())?;
                let n = by_id.get(id.as_str())?;
                Some((*pos, model.nodes[*n].x))
            })
            .collect();
        let Some(last) = children.last() else {
            continue;
        };
        let mut sorted = children.clone();
        sorted.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let joins: Vec<Segment> = sorted.windows(2).map(|w| (w[0].0, w[1].0)).collect();
        let min_x = children.iter().fold(f64::INFINITY, |m, c| js_min(m, c.0.x));
        let max_x = children
            .iter()
            .fold(f64::NEG_INFINITY, |m, c| js_max(m, c.0.x));
        let box_height = config.node_radius * PIPE_HEIGHT_FACTOR;
        let top = last.0.y - box_height / 2.0;
        if let Some(pos) = positions.get_mut(p.node.as_str()) {
            *pos = pt((min_x + max_x) / 2.0, top - square * PIPE_LIFT);
        }
        pipelines.push(PipelineLayout {
            ast: p.ast.clone(),
            bx: Rect::new(
                min_x - PIPE_PAD,
                top,
                max_x - min_x + PIPE_PAD * 2.0,
                box_height,
            ),
            joins,
        });
    }

    let end_radius = |id: &str| {
        let parent = by_id
            .get(id)
            .is_some_and(|&i| model.nodes[i].is_pipeline_parent);
        if parent {
            square / SQRT_2
        } else {
            config.node_radius
        }
    };

    // `linksOf`.
    let mut links = Vec::new();
    for link in &model.links {
        let (Some(&source), Some(&target)) = (
            positions.get(link.source.as_str()),
            positions.get(link.target.as_str()),
        ) else {
            continue;
        };
        if link.source == link.target {
            continue;
        }
        if model
            .pipelines
            .iter()
            .rev()
            .find(|p| p.node == link.target)
            .is_some_and(|p| p.components.contains(&link.source))
        {
            continue;
        }
        let dx = target.x - source.x;
        let dy = target.y - source.y;
        let length = hypot(dx, dy);
        if length == 0.0 {
            continue;
        }
        let u = pt(dx / length, dy / length);
        let fr = end_radius(&link.source);
        let tr = end_radius(&link.target);
        let from = pt(source.x + u.x * fr, source.y + u.y * fr);
        let to = pt(target.x - u.x * tr, target.y - u.y * tr);
        let forward = matches!(link.flow, Some(Flow::Forward | Flow::Bidirectional));
        let backward = matches!(link.flow, Some(Flow::Backward | Flow::Bidirectional));
        let heads = [
            backward.then(|| head(from, pt(-u.x, -u.y), HEAD_LINK)),
            forward.then(|| head(to, u, HEAD_LINK)),
        ];
        let label = link.drawn.as_ref().filter(|d| !d.text.is_empty()).map(|d| {
            let at = pt(
                (source.x + target.x) / 2.0 + u.y * LINK_LABEL_OFFSET,
                (source.y + target.y) / 2.0 - u.x * LINK_LABEL_OFFSET,
            );
            let mut rotate = (atan2(dy, dx) * HALF_TURN) / PI;
            if !(-LINK_FLIP..=LINK_FLIP).contains(&rotate) {
                rotate += HALF_TURN;
            }
            ty.place(
                Text::Label(d),
                &fonts.link,
                at,
                Anchor::Middle,
                Baseline::Middle,
                rotate,
            )
        });
        links.push(LinkLayout {
            ast: link.ast.clone(),
            from,
            to,
            dashed: link.dashed,
            heads,
            label,
        });
    }

    // `trendsOf`.
    let shorten = config.node_radius + TREND_GAP;
    let trends: Vec<TrendLayout> = model
        .trends
        .iter()
        .filter_map(|t| {
            let from = *positions.get(t.node.as_str())?;
            let target = pt(fx(t.target_x), fy(t.target_y));
            let dx = target.x - from.x;
            let dy = target.y - from.y;
            let length = hypot(dx, dy);
            let u = if length > 0.0 {
                pt(dx / length, dy / length)
            } else {
                pt(1.0, 0.0)
            };
            let to = if length > shorten {
                pt(target.x - u.x * shorten, target.y - u.y * shorten)
            } else {
                target
            };
            Some(TrendLayout {
                ast: t.ast.clone(),
                from,
                to,
                head: head(to, u, HEAD_TREND),
            })
        })
        .collect();

    // `nodeOf`.
    let nodes: Vec<NodeLayout> = model
        .nodes
        .iter()
        .map(|node| {
            let point = positions[node.id.as_str()];
            let radius = config.node_radius;
            let parent = node.is_pipeline_parent;
            let strategy = node.strategy;
            let glyph = if parent {
                Glyph::Square
            } else if strategy == Some(Strategy::Market) || node.class == NodeClass::Anchor {
                Glyph::None
            } else {
                Glyph::Circle
            };
            let glyph_radius = match glyph {
                Glyph::Square => square / 2.0,
                Glyph::Circle => radius,
                Glyph::None => 0.0,
            };
            // `labelOf`.
            let (ox, oy) = (node.label_offset_x, node.label_offset_y);
            let label = if node.class == NodeClass::Anchor {
                let at = pt(
                    point.x + ox.unwrap_or(0.0),
                    point.y + oy.unwrap_or(-ANCHOR_LIFT),
                );
                ty.place(
                    Text::Label(&node.drawn),
                    &fonts.anchor,
                    at,
                    Anchor::Middle,
                    Baseline::Middle,
                    0.0,
                )
            } else {
                let shift = if strategy.is_some() {
                    STRATEGY_SHIFT
                } else {
                    0.0
                };
                let at = pt(
                    point.x + ox.unwrap_or(config.node_label_offset + shift),
                    point.y + oy.unwrap_or(-(config.node_label_offset + shift)),
                );
                ty.place(
                    Text::Label(&node.drawn),
                    &fonts.node,
                    at,
                    Anchor::Start,
                    Baseline::Auto,
                    0.0,
                )
            };
            let overlay = strategy.map(|s| (s, radius * OVERLAY_FACTOR));
            let market = (strategy == Some(Strategy::Market)).then(|| {
                let spread = radius * SPREAD_FACTOR;
                let dx = spread * cos(SPREAD_ANGLE);
                let dy = spread * sin(SPREAD_ANGLE);
                (
                    [
                        pt(point.x, point.y - spread),
                        pt(point.x - dx, point.y + dy),
                        pt(point.x + dx, point.y + dy),
                    ],
                    radius * DOT_FACTOR,
                )
            });
            let inertia = node.inertia.then(|| {
                let half = if parent { square / 2.0 } else { radius };
                let mut offset = half + INERTIA_GAP;
                if strategy.is_some() {
                    offset += radius + INERTIA_STRATEGY_GAP;
                }
                let x = point.x + offset;
                (
                    (pt(x, point.y - half), pt(x, point.y + half)),
                    INERTIA_WIDTH,
                )
            });
            NodeLayout {
                ast: node.ast.clone(),
                class: node.class,
                point,
                glyph,
                radius: glyph_radius,
                label,
                overlay,
                market,
                inertia,
            }
        })
        .collect();

    let annotations: Vec<AnnotationLayout> = model
        .annotations
        .iter()
        .map(|a| {
            let point = pt(fx(a.x), fy(a.y));
            AnnotationLayout {
                ast: a.ast.clone(),
                point,
                radius: ANNOTATION_RADIUS,
                label: ty.place(
                    Text::Plain(&crate::v13::core::svg::js_number(a.number)),
                    &fonts.annotation_number,
                    point,
                    Anchor::Middle,
                    Baseline::Central,
                    0.0,
                ),
            }
        })
        .collect();

    // `annotationsBoxOf`.
    let annotations_box = model.annotations_box.as_ref().and_then(|(bx, by, ast)| {
        if model.annotations.is_empty() {
            return None;
        }
        let mut texts: Vec<&super::Placed> = model
            .annotations
            .iter()
            .filter(|a| !a.name.is_empty())
            .collect();
        if texts.is_empty() {
            return None;
        }
        texts.sort_by(|a, b| {
            a.number
                .partial_cmp(&b.number)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let measured: Vec<PlacedText> = texts
            .iter()
            .map(|a| {
                let l = Label {
                    text: format!(
                        "{}. {}",
                        crate::v13::core::svg::js_number(a.number),
                        a.drawn.text
                    ),
                    markdown: a.drawn.markdown,
                };
                ty.place(
                    Text::Label(&l),
                    &fonts.annotation,
                    pt(0.0, 0.0),
                    Anchor::Start,
                    Baseline::Middle,
                    0.0,
                )
            })
            .collect();
        let width = measured
            .iter()
            .fold(f64::NEG_INFINITY, |m, t| js_max(m, t.width))
            + ANNOTATION_PADDING * 2.0
            + ANNOTATION_EXTRA;
        let extra: Vec<f64> = measured
            .iter()
            .map(|t| t.height - t.label.line_height)
            .collect();
        let tallest = measured
            .iter()
            .fold(f64::NEG_INFINITY, |m, t| js_max(m, t.label.line_height));
        let below: f64 = extra.iter().fold(0.0, |s, e| s + e);
        let h =
            texts.len() as f64 * ANNOTATION_LINE + below + ANNOTATION_PADDING * 2.0 + tallest / 2.0;
        let x = js_max(padding, js_min(fx(*bx), config.width - padding - width));
        let y = js_max(padding, js_min(fy(*by), config.height - padding - h));
        let mut before = 0.0;
        let lines = measured
            .into_iter()
            .enumerate()
            .map(|(i, t)| {
                let dx = x + ANNOTATION_PADDING;
                let dy = y + ANNOTATION_PADDING + (i + 1) as f64 * ANNOTATION_LINE + before;
                before += extra[i];
                PlacedText {
                    x: t.x + dx,
                    y: t.y + dy,
                    at: pt(t.at.x + dx, t.at.y + dy),
                    ..t
                }
            })
            .collect();
        Some(AnnotationsBox {
            ast: ast.clone(),
            bx: Rect::new(x, y, width, h),
            lines,
        })
    });

    let notes: Vec<NoteLayout> = model
        .notes
        .iter()
        .map(|n| NoteLayout {
            ast: n.ast.clone(),
            label: ty.place(
                Text::Label(&n.drawn),
                &fonts.note,
                pt(fx(n.x), fy(n.y)),
                Anchor::Start,
                Baseline::Auto,
                0.0,
            ),
        })
        .collect();
    let arrows = |list: &[super::Placed], left: bool| -> Vec<AcceleratorLayout> {
        list.iter()
            .map(|a| {
                let x = fx(a.x);
                let y = fy(a.y);
                let top = y - ACC_HEIGHT / 2.0;
                let bottom = y + ACC_HEIGHT / 2.0;
                let shaft = if left {
                    x + ACC_HEAD
                } else {
                    x + ACC_WIDTH - ACC_HEAD
                };
                let tail = if left { x + ACC_WIDTH } else { x };
                let tip = if left { x } else { x + ACC_WIDTH };
                AcceleratorLayout {
                    ast: a.ast.clone(),
                    outline: [
                        pt(tail, top),
                        pt(shaft, top),
                        pt(shaft, top - ACC_FLARE),
                        pt(tip, y),
                        pt(shaft, bottom + ACC_FLARE),
                        pt(shaft, bottom),
                        pt(tail, bottom),
                    ],
                    label: ty.place(
                        Text::Label(&a.drawn),
                        &fonts.accelerator,
                        pt(x + ACC_WIDTH / 2.0, bottom + ACC_LABEL_GAP),
                        Anchor::Middle,
                        Baseline::Auto,
                        0.0,
                    ),
                }
            })
            .collect()
    };
    let accelerators = arrows(&model.accelerators, false);
    let deaccelerators = arrows(&model.deaccelerators, true);

    let mut l = WardleyLayout {
        title,
        axis_x,
        axis_y,
        x_label,
        y_label,
        chart: (padding, chart_width),
        stages,
        grid,
        pipelines,
        links,
        trends,
        nodes,
        annotations,
        annotations_box,
        notes,
        accelerators,
        deaccelerators,
        bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
    };
    l.bounds = bounds_of(&l, width, height);
    l
}

/// `Box` of `geometry.ts`.
struct Bx(RectUnion);

impl Bx {
    fn point(&mut self, p: Point) {
        self.0.add(&Rect::new(p.x, p.y, 0.0, 0.0));
    }
    fn disc(&mut self, c: Point, r: f64) {
        self.0.add(&Rect::new(c.x - r, c.y - r, 2.0 * r, 2.0 * r));
    }
    fn line(&mut self, s: &Segment, width: f64) {
        self.disc(s.0, width / 2.0);
        self.disc(s.1, width / 2.0);
    }
    fn framed(&mut self, r: &Rect, stroke: f64) {
        let half = stroke / 2.0;
        self.0.add(&Rect::new(
            r.x - half,
            r.y - half,
            r.width + stroke,
            r.height + stroke,
        ));
    }
    /// `textCorners`.
    fn text(&mut self, t: &PlacedText) {
        let corners = [
            pt(t.x, t.y),
            pt(t.x + t.width, t.y),
            pt(t.x + t.width, t.y + t.height),
            pt(t.x, t.y + t.height),
        ];
        for p in corners {
            if t.rotate == 0.0 {
                self.point(p);
                continue;
            }
            let a = t.rotate * (PI / HALF_TURN);
            let (c, s) = (cos(a), sin(a));
            let dx = p.x - t.at.x;
            let dy = p.y - t.at.y;
            self.point(pt(t.at.x + dx * c - dy * s, t.at.y + dx * s + dy * c));
        }
    }
}

/// `boundsOf`.
fn bounds_of(l: &WardleyLayout, width: f64, height: f64) -> Rect {
    let mut b = Bx(RectUnion::new());
    b.0.add(&Rect::new(0.0, 0.0, width, height));
    if let Some(t) = &l.title {
        b.text(t);
    }
    b.line(&l.axis_x, AXIS_STROKE);
    b.line(&l.axis_y, AXIS_STROKE);
    b.text(&l.x_label);
    b.text(&l.y_label);
    for s in &l.stages {
        b.text(&s.label);
        if let Some(d) = &s.divider {
            b.line(d, STAGE_STROKE);
        }
    }
    for g in &l.grid {
        b.line(g, GRID_STROKE);
    }
    for p in &l.pipelines {
        b.framed(&p.bx, PIPE_STROKE);
        for j in &p.joins {
            b.line(j, PIPE_JOIN_STROKE);
        }
    }
    for link in &l.links {
        b.line(&(link.from, link.to), LINK_STROKE);
        for h in link.heads.iter().flatten() {
            for p in h {
                b.point(*p);
            }
        }
        if let Some(t) = &link.label {
            b.text(t);
        }
    }
    for t in &l.trends {
        b.line(&(t.from, t.to), TREND_STROKE);
        for p in &t.head {
            b.point(*p);
        }
    }
    for n in &l.nodes {
        let stroke = NODE_STROKE / 2.0;
        if n.glyph != Glyph::None {
            b.disc(n.point, n.radius + stroke);
        }
        if let Some((_, r)) = n.overlay {
            b.disc(n.point, r + stroke);
        }
        if let Some((dots, r)) = &n.market {
            for d in dots {
                b.disc(*d, r + DOT_STROKE / 2.0);
            }
        }
        if let Some((line, w)) = &n.inertia {
            b.line(line, *w);
        }
        b.text(&n.label);
    }
    for a in &l.annotations {
        b.disc(a.point, a.radius + ANNOTATION_STROKE / 2.0);
        b.text(&a.label);
    }
    if let Some(bx) = &l.annotations_box {
        b.framed(&bx.bx, ANNOTATION_BOX_STROKE);
        for t in &bx.lines {
            b.text(t);
        }
    }
    for n in &l.notes {
        b.text(&n.label);
    }
    for a in l.accelerators.iter().chain(&l.deaccelerators) {
        for p in &a.outline {
            b.disc(*p, ACC_STROKE / 2.0);
        }
        b.text(&a.label);
    }
    b.0.rect()
}
