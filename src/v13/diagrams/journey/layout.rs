//! Lays out a user journey. Ports `src/layout/{layout,env,metrics,extent,faces,types}.ts` of
//! `@mermaid-js/diagram-journey` (warnings are dropped).

use std::collections::HashMap;

use super::{drawn_score, JourneyModel, SCORE_MAX, SCORE_MID, SCORE_MIN};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::{check_font_family, js_trim};
use crate::v13::core::svg::PathBuilder;
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::diagrams::charts_common::font_size_px;
use crate::v13::shared::layout::{Rect, RectUnion};

pub(super) const SECTION_SLOTS: usize = 8;
pub(super) const NORMAL: f64 = 400.0;
const TITLE_WEIGHT: f64 = 700.0;
const MAX_LENGTH: f64 = 10000.0;

// `FIXED`.
const BAND_TOP: f64 = 50.0;
const TASK_ROWS: f64 = 2.0;
const ACTIVITY_ROWS: f64 = 4.0;
const ACTIVITY_STROKE: f64 = 4.0;
const HEAD_BACK: f64 = 5.0;
const HEAD_REACH: f64 = 1.0;
const HEAD_HALF: f64 = 2.0;
const LEGEND_TOP: f64 = 60.0;
const LEGEND_ROW: f64 = 20.0;
const LEGEND_DOT_X: f64 = 20.0;
const LEGEND_TEXT_X: f64 = 40.0;
const LEGEND_BASELINE: f64 = 7.0;
pub(super) const DOT_RADIUS: f64 = 7.0;
pub(super) const DOT_STROKE: f64 = 1.0;
const DOT_START: f64 = 14.0;
const DOT_STEP: f64 = 10.0;
const FACE_TOP: f64 = 300.0;
const FACE_STEP: f64 = 30.0;
const FACE_RADIUS: f64 = 15.0;
pub(super) const FACE_STROKE: f64 = 2.0;
const EYE_OFFSET: f64 = FACE_RADIUS / 3.0;
const EYE_RADIUS: f64 = 1.5;
const MOUTH_OUTER: f64 = FACE_RADIUS / 2.0;
const MOUTH_INNER: f64 = FACE_RADIUS / 2.2;
const SMILE_DROP: f64 = 2.0;
const SAD_DROP: f64 = 7.0;
const FLAT_DROP: f64 = 7.0;
const FLAT_HALF: f64 = 5.0;
pub(super) const TASK_LINE_STROKE: f64 = 1.0;
pub(super) const TASK_DASH: f64 = 4.0;
pub(super) const TASK_GAP: f64 = 2.0;
pub(super) const CORNER_RADIUS: f64 = 3.0;
pub(super) const BOX_STROKE: f64 = 1.0;
pub(super) const EYE_STROKE: f64 = 2.0;
pub(super) const MOUTH_STROKE: f64 = 1.0;
const TITLE_BASELINE: f64 = 25.0;

/// `ConfigLengths`.
struct Metrics {
    margin_x: f64,
    margin_y: f64,
    left_margin: f64,
    max_label_width: f64,
    width: f64,
    height: f64,
    task_margin: f64,
    box_text_margin: f64,
}

fn metrics(ctx: &RenderContext<'_>) -> Metrics {
    let set = |key: &str, fallback: f64| match ctx.config.at(&format!("journey.{key}")) {
        Some(Value::Num(n)) if (0.0..=MAX_LENGTH).contains(n) => *n,
        _ => fallback,
    };
    Metrics {
        margin_x: set("diagramMarginX", 50.0),
        margin_y: set("diagramMarginY", 10.0),
        left_margin: set("leftMargin", 150.0),
        max_label_width: set("maxLabelWidth", 360.0),
        width: set("width", 150.0),
        height: set("height", 50.0),
        task_margin: set("taskMargin", 50.0),
        box_text_margin: set("boxTextMargin", 5.0),
    }
}

/// `Fonts`.
pub(super) struct Fonts {
    pub task: FontKey,
    pub legend: FontKey,
    pub title: FontKey,
}

/// `fontsOf`.
pub(super) fn fonts_of(ctx: &RenderContext<'_>) -> Fonts {
    let family = ctx.theme.value("fontFamily");
    let size = ctx.theme.number("fontSize");
    let family_of = |key: &str| match ctx.config.at(&format!("journey.{key}")) {
        Some(Value::Str(f)) if !js_trim(f).is_empty() => {
            check_font_family(f).unwrap_or_else(|| family.clone())
        }
        _ => family.clone(),
    };
    let size_of = |key: &str, fallback: f64| match font_size_px(
        ctx.config.at(&format!("journey.{key}")),
        size,
    ) {
        Some(s) if s > 0.0 => s,
        _ => fallback,
    };
    let title_fallback = font_size_px(Some(&Value::Str("4ex".into())), size).unwrap_or(size);
    Fonts {
        task: FontKey {
            family: family_of("taskFontFamily"),
            size: size_of("taskFontSize", size),
            weight: NORMAL,
        },
        legend: FontKey {
            family: family.clone(),
            size,
            weight: NORMAL,
        },
        title: FontKey {
            family: family_of("titleFontFamily"),
            size: size_of("titleFontSize", title_fallback),
            weight: TITLE_WEIGHT,
        },
    }
}

/// `PlacedLabel`.
#[derive(Debug, Clone)]
pub(super) struct Placed {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: MeasuredLabel,
}

impl Placed {
    pub fn centre(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Circle {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
}

pub(super) struct Dot {
    pub actor: String,
    pub ast: Option<String>,
    pub slot: usize,
    pub c: Circle,
}

pub(super) struct LegendEntry {
    pub actor: String,
    pub dot: Dot,
    pub label: Placed,
}

pub(super) struct Band {
    pub rect: Rect,
    pub ast: String,
    pub section: Option<usize>,
    pub slot: usize,
    pub label: Option<Placed>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mouth {
    Smile,
    Sad,
    Flat,
}

pub(super) struct Face {
    pub c: Circle,
    pub mouth: Mouth,
    pub mouth_path: String,
    pub eyes: [Circle; 2],
}

pub(super) struct TaskBox {
    pub rect: Rect,
    pub ast: String,
    pub slot: usize,
    pub band: Option<usize>,
    pub label: Option<Placed>,
    pub line: (f64, f64, f64),
    pub face: Face,
    pub dots: Vec<Dot>,
}

pub(super) struct Activity {
    pub y: f64,
    pub x1: f64,
    pub x2: f64,
    pub stroke_width: f64,
    pub head: String,
}

/// `JourneyLayout`.
pub(super) struct JourneyLayout {
    pub legend: Vec<LegendEntry>,
    pub bands: Vec<Band>,
    pub tasks: Vec<TaskBox>,
    pub activity: Activity,
    pub title: Option<Placed>,
    pub bounds: Rect,
    pub fonts: Fonts,
}

struct Env<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    m: Metrics,
    fonts: Fonts,
    always: bool,
}

impl Env<'_, '_> {
    fn measure(&self, text: &str, font: &FontKey, max: f64, keep_words: bool) -> MeasuredLabel {
        let source = label_source(text, false, self.always);
        layout_label(
            &source.text,
            font,
            if max > 0.0 { max } else { 1.0 },
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                keep_words,
                inline: Some(&self.ctx.inline),
                ..LabelOptions::default()
            },
        )
    }
}

fn centred(text: MeasuredLabel, b: &Rect) -> Option<Placed> {
    if text.lines.is_empty() {
        return None;
    }
    Some(Placed {
        x: b.x + (b.width - text.width) / 2.0,
        y: b.y + (b.height - text.height) / 2.0,
        width: text.width,
        height: text.height,
        text,
    })
}

fn mouth_of(score: f64) -> Mouth {
    if score > SCORE_MID {
        Mouth::Smile
    } else if score < SCORE_MID {
        Mouth::Sad
    } else {
        Mouth::Flat
    }
}

fn face_y(drawn: f64, drop: f64) -> f64 {
    FACE_TOP + drop + (SCORE_MAX - drawn) * FACE_STEP
}

fn arc_band(cx: f64, cy: f64, from: f64) -> String {
    let (o, i) = (MOUTH_OUTER, MOUTH_INNER);
    PathBuilder::new()
        .move_to(cx + from * o, cy)
        .arc_to(o, o, 0.0, true, true, cx - from * o, cy)
        .line_to(cx - from * i, cy)
        .arc_to(i, i, 0.0, true, false, cx + from * i, cy)
        .close()
        .done()
}

fn face_of(cx: f64, score: f64, drop: f64) -> Face {
    let cy = face_y(drawn_score(score), drop);
    let mouth = mouth_of(score);
    let mouth_path = match mouth {
        Mouth::Smile => arc_band(cx, cy + SMILE_DROP, 1.0),
        Mouth::Sad => arc_band(cx, cy + SAD_DROP, -1.0),
        Mouth::Flat => PathBuilder::new()
            .move_to(cx - FLAT_HALF, cy + FLAT_DROP)
            .line_to(cx + FLAT_HALF, cy + FLAT_DROP)
            .done(),
    };
    let eye = |side: f64| Circle {
        cx: cx + side * EYE_OFFSET,
        cy: cy - EYE_OFFSET,
        r: EYE_RADIUS,
    };
    Face {
        c: Circle {
            cx,
            cy,
            r: FACE_RADIUS,
        },
        mouth,
        mouth_path,
        eyes: [eye(-1.0), eye(1.0)],
    }
}

fn circle_rect(c: &Circle, stroke: f64) -> Rect {
    let r = c.r + stroke / 2.0;
    Rect::new(c.cx - r, c.cy - r, 2.0 * r, 2.0 * r)
}

fn placed_rect(p: &Placed) -> Rect {
    Rect::new(p.x, p.y, p.width, p.height)
}

/// `layoutJourney`.
pub(super) fn layout(model: &JourneyModel, ctx: &RenderContext<'_>) -> JourneyLayout {
    let env = Env {
        ctx,
        m: metrics(ctx),
        fonts: fonts_of(ctx),
        always: matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true))),
    };
    let m = &env.m;
    // `actorSlots`.
    let mut slots: HashMap<&str, usize> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    for a in &model.actors {
        if !a.is_empty() && !slots.contains_key(a.as_str()) {
            slots.insert(a, order.len());
            order.push(a);
        }
    }
    // `legendOf`.
    let mut legend = Vec::new();
    let mut widest: f64 = 0.0;
    let mut y = LEGEND_TOP;
    for (slot, actor) in order.iter().enumerate() {
        let text = env.measure(actor, &env.fonts.legend, m.max_label_width, false);
        widest = widest.max(text.width);
        let top = (-DOT_RADIUS).min(LEGEND_BASELINE - text.baseline);
        let bottom = DOT_RADIUS.max(LEGEND_BASELINE - text.baseline + text.height);
        let label = Placed {
            x: LEGEND_TEXT_X + 2.0 * m.box_text_margin,
            y: y + LEGEND_BASELINE - text.baseline,
            width: text.width,
            height: text.height,
            text,
        };
        legend.push(LegendEntry {
            actor: actor.to_string(),
            dot: Dot {
                actor: actor.to_string(),
                ast: None,
                slot,
                c: Circle {
                    cx: LEGEND_DOT_X,
                    cy: y,
                    r: DOT_RADIUS,
                },
            },
            label,
        });
        y += LEGEND_ROW.max(bottom - top);
    }
    let inset = 2.0 * m.box_text_margin;
    let left = if order.is_empty() {
        m.left_margin
    } else {
        m.left_margin.max(LEGEND_TEXT_X + inset + widest + inset)
    };

    // `widthsOf`.
    let all = &model.tasks;
    let names: Vec<MeasuredLabel> = all
        .iter()
        .map(|t| env.measure(&t.name, &env.fonts.task, m.width, true))
        .collect();
    let mut widths: Vec<f64> = names.iter().map(|n| m.width.max(n.width)).collect();
    let mut runs: HashMap<usize, MeasuredLabel> = HashMap::new();
    let mut run_order: Vec<usize> = Vec::new();
    let mut last = "";
    for (i, t) in all.iter().enumerate() {
        if t.section == last {
            continue;
        }
        last = &t.section;
        let mut end = i + 1;
        while all.get(end).is_some_and(|n| n.section == t.section) {
            end += 1;
        }
        let mut width = (end - i - 1) as f64 * m.task_margin;
        for w in &widths[i..end] {
            width += w;
        }
        let text = env.measure(&t.section, &env.fonts.task, width, true);
        let extra = (text.width - width) / (end - i) as f64;
        if extra > 0.0 {
            for w in &mut widths[i..end] {
                *w += extra;
            }
        }
        runs.insert(i, text);
        run_order.push(i);
    }
    let growth = |labels: &mut dyn Iterator<Item = &MeasuredLabel>| {
        let mut most: f64 = 0.0;
        for l in labels {
            most = most.max(l.height - m.height);
        }
        most
    };
    let band_growth = growth(&mut run_order.iter().map(|i| &runs[i]));
    let drop_tasks = band_growth;
    let drop_faces = band_growth + growth(&mut names.iter());

    // `tasksOf`.
    let task_y = TASK_ROWS * m.height + m.margin_y + drop_tasks;
    let mut bands: Vec<Band> = Vec::new();
    let mut tasks: Vec<TaskBox> = Vec::new();
    let mut band: Option<usize> = None;
    let mut slot = 0;
    let mut x = left;
    let line_end = face_y(SCORE_MIN, 0.0);
    for (i, (t, name)) in all.iter().zip(names).enumerate() {
        if let Some(text) = runs.remove(&i) {
            let mut count = 1;
            while all.get(i + count).is_some_and(|n| n.section == t.section) {
                count += 1;
            }
            let at = match t.section_index {
                Some(k) if k < model.sections.len() => Some(k),
                _ => model.sections.iter().rposition(|s| s.name == t.section),
            };
            band = Some(bands.len());
            slot = bands.len() % SECTION_SLOTS;
            let mut width = (count - 1) as f64 * m.task_margin;
            for w in &widths[i..i + count] {
                width += w;
            }
            let rect = Rect::new(x, BAND_TOP, width, m.height.max(text.height));
            let label = centred(text, &rect);
            bands.push(Band {
                rect,
                ast: match at {
                    Some(k) => model.sections[k].ast.clone(),
                    None => format!("s:{}", t.section),
                },
                section: at,
                slot,
                label,
            });
        }
        let width = widths[i];
        let rect = Rect::new(x, task_y, width, m.height.max(name.height));
        let cx = x + width / 2.0;
        let label = centred(name, &rect);
        let mut dots = Vec::new();
        for actor in &t.people {
            let Some(&s) = slots.get(actor.as_str()) else {
                continue;
            };
            let ast = t.mentions.get(dots.len()).cloned();
            dots.push(Dot {
                actor: actor.clone(),
                ast,
                slot: s,
                c: Circle {
                    cx: x + DOT_START + dots.len() as f64 * DOT_STEP,
                    cy: task_y,
                    r: DOT_RADIUS,
                },
            });
        }
        tasks.push(TaskBox {
            rect,
            ast: t.ast.clone(),
            slot,
            band,
            label,
            line: (cx, task_y, (line_end + drop_faces).max(task_y)),
            face: face_of(cx, t.score, drop_faces),
            dots,
        });
        x += width + m.task_margin;
    }

    // `activityOf`.
    let end = tasks.last().map_or(left, |t| t.rect.x + t.rect.width);
    let w = ACTIVITY_STROKE;
    let tip = end + m.task_margin;
    let x2 = tip - HEAD_REACH * w;
    let ay = ACTIVITY_ROWS * m.height + drop_faces;
    let back = x2 - HEAD_BACK * w;
    let head = PathBuilder::new()
        .move_to(back, ay - HEAD_HALF * w)
        .line_to(back, ay + HEAD_HALF * w)
        .line_to(tip, ay)
        .close()
        .done();
    let activity = Activity {
        y: ay,
        x1: left,
        x2,
        stroke_width: w,
        head,
    };

    // `titleOf`.
    let title = model.title.as_ref().and_then(|t| {
        let text = env.measure(t, &env.fonts.title, f64::INFINITY, false);
        let last = text.lines.len().checked_sub(1)?;
        let shift = text.baseline_of(last) - text.baseline_of(0);
        Some(Placed {
            x: left,
            y: TITLE_BASELINE - text.baseline - shift,
            width: text.width,
            height: text.height,
            text,
        })
    });

    // `drawnRects` and their union.
    let mut u = RectUnion::new();
    if let Some(t) = &title {
        u.add(&placed_rect(t));
    }
    for e in &legend {
        u.add(&circle_rect(&e.dot.c, DOT_STROKE));
        u.add(&placed_rect(&e.label));
    }
    for b in &bands {
        u.add(&b.rect);
        if let Some(l) = &b.label {
            u.add(&placed_rect(l));
        }
    }
    for t in &tasks {
        u.add(&t.rect);
        if let Some(l) = &t.label {
            u.add(&placed_rect(l));
        }
        let half = TASK_LINE_STROKE / 2.0;
        u.add(&Rect::new(
            t.line.0 - half,
            t.line.1,
            2.0 * half,
            t.line.2 - t.line.1,
        ));
        u.add(&circle_rect(&t.face.c, FACE_STROKE));
        for d in &t.dots {
            u.add(&circle_rect(&d.c, DOT_STROKE));
        }
    }
    let a = &activity;
    let a_tip = a.x2 + HEAD_REACH * a.stroke_width;
    let a_half = (a.stroke_width / 2.0).max(HEAD_HALF * a.stroke_width);
    u.add(&Rect::new(a.x1, a.y - a_half, a_tip - a.x1, 2.0 * a_half));
    let b = u.rect();
    let bounds = Rect::new(
        b.x - m.margin_x,
        b.y - m.margin_y,
        b.width + 2.0 * m.margin_x,
        b.height + 2.0 * m.margin_y,
    );
    JourneyLayout {
        legend,
        bands,
        tasks,
        activity,
        title,
        bounds,
        fonts: env.fonts,
    }
}
