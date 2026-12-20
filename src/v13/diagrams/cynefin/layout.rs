//! The cynefin layout: the canvas, the boundaries, the fixed texts, the item badges and the
//! transitions. Ports `src/layout/{layout,config,metrics,geometry,boundaries,random}.ts` and
//! `src/theme/lengths.ts` of `@mermaid-js/diagram-cynefin`.

use super::{
    domain_meta, domain_title, CynefinModel, CynefinTransition, Domain, CHAOTIC, CLEAR, COMPLEX,
    COMPLICATED, CONFUSION,
};
use crate::jsmath::hypot;
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::{
    label_source, layout_label, style, FontKey, LabelOptions, MeasuredLabel,
};
use crate::v13::shared::layout::{PlacedLabel, Rect, RectUnion};

/// `QUADRANTS`, in drawing order.
const QUADRANTS: [Domain; 4] = [COMPLEX, COMPLICATED, CHAOTIC, CLEAR];
/// `DOMAINS`.
const DOMAINS: [Domain; 5] = [COMPLEX, COMPLICATED, CHAOTIC, CLEAR, CONFUSION];

// `metrics.ts`.
const HEADROOM: f64 = 16.0;
const ELLIPSE_RADIUS: f64 = 0.15;
const QUADRANT_LABEL_DY: f64 = -30.0;
const CONFUSION_LABEL_DY: f64 = -10.0;
const MODEL_DY: f64 = -10.0;
const PRACTICE_DY: f64 = 5.0;
const DISORDER_DY: f64 = 8.0;
const BADGE_HEIGHT: f64 = 26.0;
const BADGE_PADDING_X: f64 = 10.0;
const BADGE_GAP: f64 = 4.0;
pub(super) const BADGE_RADIUS: f64 = 4.0;
const MAX_CONFUSION: usize = 3;
pub(super) const ITEM_STROKE: f64 = 1.0;
const BEND: f64 = 0.15;
const LABEL_DY: f64 = -6.0;
const MARKER_BOX: f64 = 10.0;
const MARKER_REF_X: f64 = 9.0;
const MARKER_REF_Y: f64 = 5.0;
const MARKER_WIDTH: f64 = 6.0;
const TITLE_PADDING_SHARE: f64 = -0.5;
const TITLE_SIZE_DELTA: f64 = 2.0;
const SMALLER_DELTA: f64 = -1.0;
pub(super) const BOLD: f64 = 700.0;
const NORMAL: f64 = 400.0;
pub(super) const ELLIPSE_STROKE_WIDTH: f64 = 1.5;
const SEGMENTS: usize = 7;
const JITTER_SPAN: f64 = 2.0;
const CONTROL_SHARE: f64 = 1.5;
const FOLD_JITTER_STEP: f64 = 17.0;
const FOLD_CONTROL_STEP: f64 = 31.0;
const FOLD_CONTROL_OFFSET: f64 = 7.0;
const HORIZON_SEED_OFFSET: f64 = 100.0;
const HORIZON_JITTER_STEP: f64 = 23.0;
const HORIZON_CONTROL_STEP: f64 = 37.0;
const HORIZON_CONTROL_OFFSET: f64 = 11.0;
const CLIFF_AMPLITUDE: f64 = 0.03;
const CLIFF_TOP: f64 = 0.5;
const CLIFF_FIRST: [(f64, f64); 3] = [(1.0, 0.2), (-1.5, 0.55), (0.5, 0.75)];
const CLIFF_SECOND: [(f64, f64); 3] = [(-1.0, 0.85), (0.3, 0.95), (0.0, 1.0)];

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Point {
    pub x: f64,
    pub y: f64,
}

const fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}

/// `CubicSegment`: two control points and the end.
pub(super) type Segment = [Point; 3];

/// `CubicCurve`.
#[derive(Debug, Clone)]
pub(super) struct Curve {
    pub from: Point,
    pub segments: Vec<Segment>,
}

/// A text font of the diagram (`CynefinFont`).
#[derive(Debug, Clone)]
pub(super) struct Font {
    pub key: FontKey,
    pub italic: bool,
}

pub(super) struct Quadrant {
    pub name: Domain,
    pub rect: Rect,
    pub center: Point,
    pub ast: Option<String>,
}

pub(super) struct Ellipse {
    pub center: Point,
    pub rx: f64,
    pub ry: f64,
    pub ast: Option<String>,
}

pub(super) struct FixedText {
    pub domain: Domain,
    pub label: PlacedLabel,
}

pub(super) struct Badge {
    pub domain: Domain,
    pub rect: Rect,
    pub label: PlacedLabel,
    /// (ast, id) of an item; `None` for the overflow badge.
    pub item: Option<(String, String)>,
}

pub(super) struct TransitionLayout {
    pub from: Domain,
    pub to: Domain,
    pub ast: String,
    pub start: Point,
    pub control: Point,
    pub end: Point,
    pub head: [Point; 3],
    pub label: Option<PlacedLabel>,
}

pub(super) struct Strokes {
    pub boundary: f64,
    pub cliff: f64,
    pub arrow: f64,
}

/// `CynefinLayout`.
pub(super) struct CynefinLayout {
    pub offset: Point,
    pub show_descriptions: bool,
    pub quadrants: Vec<Quadrant>,
    pub confusion: Ellipse,
    pub fold: Curve,
    pub horizon: Curve,
    pub cliff: Curve,
    pub strokes: Strokes,
    pub labels: Vec<FixedText>,
    pub subtitles: Vec<FixedText>,
    pub items: Vec<Badge>,
    pub overflow: Option<Badge>,
    pub transitions: Vec<TransitionLayout>,
    pub title: Option<PlacedLabel>,
    pub fonts: Fonts,
    pub view_box: Rect,
}

pub(super) struct Fonts {
    pub label: Font,
    pub subtitle: Font,
    pub item: Font,
    pub transition: Font,
    pub title: Font,
}

/// `CynefinOptions`.
struct Options {
    width: f64,
    height: f64,
    padding: f64,
    show: bool,
    amplitude: f64,
    seed: f64,
}

/// `cynefinOptions` (its warnings are not reported).
fn options(ctx: &RenderContext<'_>) -> Options {
    let (dw, dh, dp) = (800.0, 600.0, 40.0);
    let fits = |w: f64, h: f64, p: f64| {
        ((w + 2.0 * p) * HEADROOM).is_finite() && ((h + 2.0 * p) * HEADROOM).is_finite()
    };
    let size = |key: &str, min: f64, default: f64, ok: &dyn Fn(f64) -> bool| -> f64 {
        match ctx.config.at(&format!("cynefin.{key}")) {
            Some(Value::Num(v)) if v.is_finite() && *v >= min && ok(*v) => *v,
            _ => default,
        }
    };
    let width = size("width", 1.0, dw, &|v| fits(v, dh, dp));
    let height = size("height", 1.0, dh, &|v| fits(dw, v, dp));
    let padding = size("padding", 0.0, dp, &|v| fits(width, height, v));
    let amplitude = match ctx.config.at("cynefin.boundaryAmplitude") {
        Some(Value::Num(v)) if !v.is_nan() => v.clamp(0.0, 50.0),
        _ => 8.0,
    };
    let seed = match ctx.config.at("cynefin.seed") {
        Some(Value::Num(v)) if v.is_finite() => *v,
        _ => 0.0,
    };
    let show = match ctx.config.at("cynefin.showDomainDescriptions") {
        None => true,
        Some(v) => truthy(v),
    };
    Options {
        width,
        height,
        padding,
        show,
        amplitude,
        seed,
    }
}

/// JavaScript's `Boolean(v)`.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Num(n) => *n != 0.0 && !n.is_nan(),
        Value::Str(s) => !s.is_empty(),
        _ => true,
    }
}

/// JavaScript `ToInt32`.
fn to_int32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    v.trunc().rem_euclid(4_294_967_296.0) as u32 as i32
}

/// `seededRandom` (mulberry32).
fn seeded_random(seed: f64) -> f64 {
    let mut t = to_int32(seed + f64::from(0x6d2b_79f5_u32)) as u32;
    t = (t ^ (t >> 15)).wrapping_mul(t | 1);
    t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
    f64::from(t ^ (t >> 14)) / 4_294_967_296.0
}

/// `hashString`.
fn hash_string(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |hash, ch| {
        hash.wrapping_shl(5)
            .wrapping_sub(hash)
            .wrapping_add(i32::from(ch))
    })
}

/// `resolveSeed`.
fn resolve_seed(seed: f64, id_prefix: &str) -> f64 {
    if seed.is_finite() && seed != 0.0 {
        seed
    } else {
        f64::from(hash_string(id_prefix))
    }
}

fn direction(i: usize) -> f64 {
    if i % 2 == 0 {
        1.0
    } else {
        -1.0
    }
}

/// `foldCurve`.
fn fold_curve(width: f64, height: f64, seed: f64, amplitude: f64) -> Curve {
    let cx = width / 2.0;
    let step = height / SEGMENTS as f64;
    let points: Vec<Point> = (0..=SEGMENTS)
        .map(|i| {
            let jitter =
                seeded_random(seed + i as f64 * FOLD_JITTER_STEP) * amplitude * JITTER_SPAN
                    - amplitude;
            pt(cx + jitter, i as f64 * step)
        })
        .collect();
    let segments = (0..SEGMENTS)
        .map(|i| {
            let (p0, p1) = (points[i], points[i + 1]);
            let mid_y = (p0.y + p1.y) / 2.0;
            let offset = amplitude
                * CONTROL_SHARE
                * direction(i)
                * seeded_random(seed + i as f64 * FOLD_CONTROL_STEP + FOLD_CONTROL_OFFSET);
            [pt(p0.x + offset, mid_y), pt(p1.x - offset, mid_y), p1]
        })
        .collect();
    Curve {
        from: points[0],
        segments,
    }
}

/// `horizonCurve`.
fn horizon_curve(width: f64, height: f64, seed: f64, amplitude: f64) -> Curve {
    let s = seed + HORIZON_SEED_OFFSET;
    let cy = height / 2.0;
    let step = width / SEGMENTS as f64;
    let points: Vec<Point> = (0..=SEGMENTS)
        .map(|i| {
            let jitter =
                seeded_random(s + i as f64 * HORIZON_JITTER_STEP) * amplitude * JITTER_SPAN
                    - amplitude;
            pt(i as f64 * step, cy + jitter)
        })
        .collect();
    let segments = (0..SEGMENTS)
        .map(|i| {
            let (p0, p1) = (points[i], points[i + 1]);
            let mid_x = (p0.x + p1.x) / 2.0;
            let offset = amplitude
                * CONTROL_SHARE
                * direction(i)
                * seeded_random(s + i as f64 * HORIZON_CONTROL_STEP + HORIZON_CONTROL_OFFSET);
            [pt(mid_x, p0.y + offset), pt(mid_x, p1.y - offset), p1]
        })
        .collect();
    Curve {
        from: points[0],
        segments,
    }
}

/// `cliffCurve`.
fn cliff_curve(width: f64, height: f64) -> Curve {
    let cx = width / 2.0;
    let top = height * CLIFF_TOP;
    let amplitude = width * CLIFF_AMPLITUDE;
    let at = |(fx, fy): (f64, f64)| pt(cx + amplitude * fx, top + (height - top) * fy);
    Curve {
        from: pt(cx, top),
        segments: vec![
            [at(CLIFF_FIRST[0]), at(CLIFF_FIRST[1]), at(CLIFF_FIRST[2])],
            [
                at(CLIFF_SECOND[0]),
                at(CLIFF_SECOND[1]),
                at(CLIFF_SECOND[2]),
            ],
        ],
    }
}

fn map_y(c: &Curve, f: impl Fn(f64) -> f64) -> Curve {
    let at = |p: Point| pt(p.x, f(p.y));
    Curve {
        from: at(c.from),
        segments: c
            .segments
            .iter()
            .map(|s| [at(s[0]), at(s[1]), at(s[2])])
            .collect(),
    }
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

/// `cubicRange`.
fn cubic_range(p0: f64, p1: f64, p2: f64, p3: f64) -> (f64, f64) {
    let mut lo = js_min(p0, p3);
    let mut hi = js_max(p0, p3);
    let a0 = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b0 = 2.0 * (p0 - 2.0 * p1 + p2);
    let c0 = p1 - p0;
    let scale = js_max(js_max(a0.abs(), b0.abs()), c0.abs());
    let mut roots = [f64::NAN; 2];
    if scale > 0.0 {
        let (a, b, c) = (a0 / scale, b0 / scale, c0 / scale);
        if a == 0.0 {
            roots[0] = -c / b;
        } else {
            let disc = b * b - 4.0 * a * c;
            if disc >= 0.0 {
                let s = disc.sqrt();
                roots = [(-b + s) / (2.0 * a), (-b - s) / (2.0 * a)];
            }
        }
    }
    for t in roots {
        if !(t > 0.0 && t < 1.0) {
            continue;
        }
        let u = 1.0 - t;
        let v = u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3;
        lo = js_min(lo, v);
        hi = js_max(hi, v);
    }
    (lo, hi)
}

/// `quadRange`.
fn quad_range(p0: f64, p1: f64, p2: f64) -> (f64, f64) {
    let mut lo = js_min(p0, p2);
    let mut hi = js_max(p0, p2);
    let d = p0 - 2.0 * p1 + p2;
    if d != 0.0 {
        let t = (p0 - p1) / d;
        if t > 0.0 && t < 1.0 {
            let u = 1.0 - t;
            let v = u * u * p0 + 2.0 * u * t * p1 + t * t * p2;
            lo = js_min(lo, v);
            hi = js_max(hi, v);
        }
    }
    (lo, hi)
}

fn rect_of((x0, x1): (f64, f64), (y0, y1): (f64, f64)) -> Rect {
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// `cubicBox`.
fn cubic_box(c: &Curve) -> Rect {
    let mut b = RectUnion::new();
    let mut p = c.from;
    for s in &c.segments {
        b.add(&rect_of(
            cubic_range(p.x, s[0].x, s[1].x, s[2].x),
            cubic_range(p.y, s[0].y, s[1].y, s[2].y),
        ));
        p = s[2];
    }
    if c.segments.is_empty() {
        b.add(&Rect::new(p.x, p.y, 0.0, 0.0));
    }
    b.rect()
}

fn grow(r: Rect, by: f64) -> Rect {
    Rect::new(r.x - by, r.y - by, r.width + 2.0 * by, r.height + 2.0 * by)
}

/// `centered`.
fn centered(text: MeasuredLabel, cx: f64, cy: f64) -> PlacedLabel {
    PlacedLabel {
        x: cx - text.width / 2.0,
        y: cy - text.height / 2.0,
        width: text.width,
        height: text.height,
        text,
    }
}

/// `extraLines`.
fn extra_lines(t: &MeasuredLabel) -> f64 {
    js_max(0.0, t.height - t.line_height)
}

/// `firstBadgeTop`.
fn first_badge_top(name: Domain, desc: bool) -> f64 {
    match (name == CONFUSION, desc) {
        (true, true) => 22.0,
        (true, false) => 14.0,
        (false, true) => 25.0,
        (false, false) => 15.0,
    }
}

/// `drawnItems`.
pub(super) fn drawn_items<T>(name: Domain, items: &[T]) -> &[T] {
    if name == CONFUSION {
        &items[..items.len().min(MAX_CONFUSION)]
    } else {
        items
    }
}

struct Env<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    always: bool,
}

impl Env<'_, '_> {
    fn options(f: &Font, markup: crate::v13::core::text::Markup) -> LabelOptions {
        LabelOptions {
            markup,
            style: if f.italic { style::ITALIC } else { 0 },
            ..LabelOptions::default()
        }
    }

    fn plain(&self, text: &str, f: &Font) -> MeasuredLabel {
        layout_label(
            text,
            &f.key,
            f64::INFINITY,
            &self.ctx.measurer,
            Self::options(f, Default::default()),
        )
    }

    fn rich(&self, text: &str, f: &Font, markdown: bool) -> MeasuredLabel {
        let written = if markdown && text.len() >= 2 {
            &text[1..text.len() - 1]
        } else {
            text
        };
        let source = label_source(written, markdown, self.always);
        layout_label(
            &source.text,
            &f.key,
            f64::INFINITY,
            &self.ctx.measurer,
            Self::options(f, source.markup),
        )
    }
}

/// `layoutCynefin`.
pub(super) fn layout(model: &CynefinModel, ctx: &RenderContext<'_>) -> CynefinLayout {
    let o = options(ctx);
    let th = &ctx.theme;
    let (domain_size, item_size) = (
        th.number("cynefinDomainFontSize"),
        th.number("cynefinItemFontSize"),
    );
    let strokes = Strokes {
        boundary: th.number("cynefinBoundaryWidth"),
        cliff: th.number("cynefinCliffWidth"),
        arrow: th.number("cynefinArrowWidth"),
    };
    let family = th.value("fontFamily");
    let font = |size: f64, weight: f64, italic: bool| Font {
        key: FontKey {
            family: family.clone(),
            size,
            weight,
        },
        italic,
    };
    let smaller = item_size + SMALLER_DELTA;
    let fonts = Fonts {
        label: font(domain_size, BOLD, false),
        subtitle: font(smaller, NORMAL, true),
        item: font(item_size, NORMAL, false),
        transition: font(smaller, NORMAL, false),
        title: font(domain_size + TITLE_SIZE_DELTA, BOLD, false),
    };
    let env = Env {
        ctx,
        always: matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true))),
    };
    let declared = |d: Domain| model.domains.iter().find(|x| x.name == d);

    // `itemLabels`.
    let lists: Vec<Option<Vec<MeasuredLabel>>> = (0..5)
        .map(|name| {
            let items = &declared(name)?.items;
            (!items.is_empty()).then(|| {
                drawn_items(name, items)
                    .iter()
                    .map(|i| env.rich(&i.label, &fonts.item, i.markdown))
                    .collect()
            })
        })
        .collect();

    // `rowsOf`.
    let hh = o.height / 2.0;
    let hw = o.width / 2.0;
    let row = |names: [Domain; 2]| {
        let mut height = hh;
        for name in names {
            let Some(labels) = &lists[name] else { continue };
            let mut end = hh / 2.0 + first_badge_top(name, o.show);
            for t in labels {
                end += BADGE_HEIGHT + extra_lines(t) + BADGE_GAP;
            }
            if end > height {
                height = end;
            }
        }
        height
    };
    let (top, bottom) = (row([COMPLEX, COMPLICATED]), row([CHAOTIC, CLEAR]));

    // `canvasOf`.
    let ast_of = |d: Domain| declared(d).map(|x| x.ast.clone());
    let quadrants: Vec<Quadrant> = QUADRANTS
        .iter()
        .map(|&name| {
            let (x, y, h) = match name {
                COMPLEX => (0.0, 0.0, top),
                COMPLICATED => (hw, 0.0, top),
                CHAOTIC => (0.0, top, bottom),
                _ => (hw, top, bottom),
            };
            Quadrant {
                name,
                rect: Rect::new(x, y, hw, h),
                center: pt(x + hw / 2.0, y + hh / 2.0),
                ast: ast_of(name),
            }
        })
        .collect();
    let confusion = Ellipse {
        center: pt(o.width / 2.0, top),
        rx: o.width * ELLIPSE_RADIUS,
        ry: o.height * ELLIPSE_RADIUS,
        ast: ast_of(CONFUSION),
    };
    let center = |d: Domain| {
        if d == CONFUSION {
            confusion.center
        } else {
            quadrants[QUADRANTS.iter().position(|&q| q == d).unwrap_or(0)].center
        }
    };

    // `boundariesOf`.
    let seed = resolve_seed(o.seed, ctx.id_prefix);
    let fold = fold_curve(o.width, top + bottom, seed, o.amplitude);
    let mut horizon = horizon_curve(o.width, o.height, seed, o.amplitude);
    let mut cliff = cliff_curve(o.width, o.height);
    if !(top == hh && bottom == hh) {
        horizon = map_y(&horizon, |y| y - hh + top);
        cliff = map_y(&cliff, |y| top + (y - hh) * (bottom / hh));
    }

    // `fixedTexts`.
    let desc = o.show;
    let mut labels: Vec<FixedText> = quadrants
        .iter()
        .map(|q| FixedText {
            domain: q.name,
            label: centered(
                env.plain(domain_title(q.name), &fonts.label),
                q.center.x,
                q.center.y + if desc { QUADRANT_LABEL_DY } else { 0.0 },
            ),
        })
        .collect();
    let (ex, ey) = (confusion.center.x, confusion.center.y);
    labels.push(FixedText {
        domain: CONFUSION,
        label: centered(
            env.plain(domain_title(CONFUSION), &fonts.label),
            ex,
            ey + if desc { CONFUSION_LABEL_DY } else { 0.0 },
        ),
    });
    let mut subtitles = Vec::new();
    if desc {
        for q in &quadrants {
            let (m, p) = domain_meta(q.name);
            for (text, dy) in [(m, MODEL_DY), (p, PRACTICE_DY)] {
                subtitles.push(FixedText {
                    domain: q.name,
                    label: centered(
                        env.plain(text, &fonts.subtitle),
                        q.center.x,
                        q.center.y + dy,
                    ),
                });
            }
        }
        subtitles.push(FixedText {
            domain: CONFUSION,
            label: centered(
                env.plain(domain_meta(CONFUSION).1, &fonts.subtitle),
                ex,
                ey + DISORDER_DY,
            ),
        });
    }

    // `badges`.
    let mut items = Vec::new();
    let mut overflow = None;
    for name in DOMAINS {
        let (Some(domain), Some(texts)) = (declared(name), &lists[name]) else {
            continue;
        };
        let c = center(name);
        let shown = drawn_items(name, &domain.items);
        let mut top_y = c.y + first_badge_top(name, o.show);
        let mut badge = |text: MeasuredLabel, item: Option<(String, String)>| {
            let width = text.width + BADGE_PADDING_X * 2.0;
            let height = BADGE_HEIGHT + extra_lines(&text);
            let rect = Rect::new(c.x - width / 2.0, top_y, width, height);
            top_y += height + BADGE_GAP;
            Badge {
                domain: name,
                rect,
                label: centered(text, c.x, rect.y + height / 2.0),
                item,
            }
        };
        for (i, item) in shown.iter().enumerate() {
            items.push(badge(
                texts[i].clone(),
                Some((item.ast.clone(), item.label.clone())),
            ));
        }
        let count = domain.items.len() - shown.len();
        if count > 0 {
            overflow = Some(badge(
                env.plain(&format!("+{count} more"), &fonts.item),
                None,
            ));
        }
    }

    let transitions: Vec<TransitionLayout> = model
        .transitions
        .iter()
        .filter(|t| t.from != t.to)
        .map(|t| transition(&env, &fonts, t, center(t.from), center(t.to), strokes.arrow))
        .collect();

    let title = model.title.as_ref().map(|t| {
        let text = env.rich(t, &fonts.title, false);
        let last_line = o.padding * TITLE_PADDING_SHARE;
        let y = last_line + text.line_height / 2.0 - text.height;
        let x = o.width / 2.0 - text.width / 2.0;
        PlacedLabel {
            x,
            y,
            width: text.width,
            height: text.height,
            text,
        }
    });

    // `boundsOf`.
    let p = o.padding;
    let mut b = RectUnion::new();
    b.add(&Rect::new(
        -p,
        -p,
        o.width + 2.0 * p,
        top + bottom + 2.0 * p,
    ));
    for q in &quadrants {
        b.add(&q.rect);
    }
    let e = &confusion;
    b.add(&grow(
        Rect::new(e.center.x - e.rx, e.center.y - e.ry, 2.0 * e.rx, 2.0 * e.ry),
        ELLIPSE_STROKE_WIDTH / 2.0,
    ));
    b.add(&grow(cubic_box(&fold), strokes.boundary / 2.0));
    b.add(&grow(cubic_box(&horizon), strokes.boundary / 2.0));
    b.add(&grow(cubic_box(&cliff), strokes.cliff / 2.0));
    for t in labels.iter().chain(&subtitles) {
        b.add(&t.label.rect());
    }
    for badge in items.iter().chain(&overflow) {
        b.add(&grow(badge.rect, ITEM_STROKE / 2.0));
        b.add(&badge.label.rect());
    }
    for t in &transitions {
        b.add(&grow(
            rect_of(
                quad_range(t.start.x, t.control.x, t.end.x),
                quad_range(t.start.y, t.control.y, t.end.y),
            ),
            strokes.arrow / 2.0,
        ));
        let mut hb = RectUnion::new();
        for h in &t.head {
            hb.add(&Rect::new(h.x, h.y, 0.0, 0.0));
        }
        b.add(&hb.rect());
        if let Some(l) = &t.label {
            b.add(&l.rect());
        }
    }
    if let Some(t) = &title {
        b.add(&t.rect());
    }
    let bounds = b.rect();
    CynefinLayout {
        offset: pt(p, p),
        show_descriptions: o.show,
        quadrants,
        confusion,
        fold,
        horizon,
        cliff,
        strokes,
        labels,
        subtitles,
        items,
        overflow,
        transitions,
        title,
        fonts,
        view_box: Rect::new(bounds.x + p, bounds.y + p, bounds.width, bounds.height),
    }
}

fn transition(
    env: &Env<'_, '_>,
    fonts: &Fonts,
    t: &CynefinTransition,
    start: Point,
    end: Point,
    arrow_width: f64,
) -> TransitionLayout {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let len = hypot(dx, dy);
    let bend = len * BEND;
    let nx = if len == 0.0 { 0.0 } else { -dy / len };
    let ny = if len == 0.0 { 0.0 } else { dx / len };
    let control = pt(
        (start.x + end.x) / 2.0 + nx * bend,
        (start.y + end.y) / 2.0 + ny * bend,
    );
    let head = arrowhead(control, end, arrow_width);
    let label = t.label.as_ref().map(|l| {
        let text = env.rich(l, &fonts.transition, t.markdown);
        let y = control.y + LABEL_DY - text.baseline - extra_lines(&text);
        PlacedLabel {
            x: control.x - text.width / 2.0,
            y,
            width: text.width,
            height: text.height,
            text,
        }
    });
    TransitionLayout {
        from: t.from,
        to: t.to,
        ast: t.ast.clone(),
        start,
        control,
        end,
        head,
        label,
    }
}

/// `arrowhead`.
fn arrowhead(control: Point, end: Point, stroke_width: f64) -> [Point; 3] {
    let dx = end.x - control.x;
    let dy = end.y - control.y;
    let len = hypot(dx, dy);
    let ux = if len == 0.0 { 1.0 } else { dx / len };
    let uy = if len == 0.0 { 0.0 } else { dy / len };
    let unit = (MARKER_WIDTH * stroke_width) / MARKER_BOX;
    let at = |mx: f64, my: f64| {
        let along = (mx - MARKER_REF_X) * unit;
        let across = (my - MARKER_REF_Y) * unit;
        pt(
            end.x + along * ux - across * uy,
            end.y + along * uy + across * ux,
        )
    };
    [
        at(0.0, 0.0),
        at(MARKER_BOX, MARKER_REF_Y),
        at(0.0, MARKER_BOX),
    ]
}
