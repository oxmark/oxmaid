//! The ishikawa custom layout.
//!
//! Ports `src/layout/{layout,geometry,metrics,side}.ts` and `src/config.ts` of
//! `@mermaid-js/diagram-ishikawa` (the fixed layout; v12's unfixed one is a parity aid only).
//! Coordinates are v12's: the head's back at `(0, spineY)`, the causes reaching into negative x.

use super::{is_upper, IshikawaModel};
use crate::jsmath;
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::shared::layout::Rect;

// metrics.ts
const SPINE_BASE: f64 = 250.0;
const SIDE_POOL: f64 = 500.0;
const SIDE_MIN: f64 = 75.0;
const SLOT_FACTOR: f64 = 2.0;
const LEAF_FACTOR: f64 = 0.2;
const BONE_STUB: f64 = 30.0;
const BONE_BASE: f64 = 60.0;
const BONE_PER_CHILD: f64 = 5.0;
const FIRST_PAIR_X: f64 = -20.0;
const LABEL_OFFSET: f64 = 11.0;
const BOX_PAD_X: f64 = 20.0;
const BOX_PAD_Y: f64 = 2.0;
const HEAD_MIN_WIDTH: f64 = 60.0;
const HEAD_MIN_HEIGHT: f64 = 40.0;
const HEAD_PAD_X: f64 = 6.0;
const HEAD_PAD_Y: f64 = 40.0;
const HEAD_LINES: f64 = 2.0;
const HEAD_CONTROL: f64 = 2.4;
const HEAD_TEXT_NUDGE: f64 = 3.0;
pub(super) const HEAD_FONT_SIZE: f64 = 14.0;
pub(super) const HEAD_WEIGHT: f64 = 600.0;
const LABEL_WEIGHT: f64 = 400.0;
const EFFECT_WRAP: f64 = 110.0;
const SUB_CAUSE_WRAP: f64 = 144.0;
const WRAP_REFERENCE_SIZE: f64 = 16.0;
const ARROW_SIZE: f64 = 6.0;
pub(super) const BONE_STROKE: f64 = 2.0;
const SUB_BONE_STROKE: f64 = 1.0;
pub(super) const OUTLINE_STROKE: f64 = 2.0;
const DEFAULT_PADDING: f64 = 20.0;

fn angle() -> f64 {
    (82.0 * std::f64::consts::PI) / 180.0
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Segment {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Arrow {
    pub tip: Point,
    pub left: Point,
    pub right: Point,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Bone {
    pub seg: Segment,
    pub stroke: f64,
    pub arrow: Arrow,
}

/// A measured label and the box its text takes.
#[derive(Debug, Clone)]
pub(super) struct Placed {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: MeasuredLabel,
}

pub(super) struct Head {
    pub top: Point,
    pub bottom: Point,
    pub control: Point,
    pub label: Placed,
}

pub(super) struct SubCause {
    pub cause: usize,
    /// `align`, `up` or `down`.
    pub kind: &'static str,
    pub bone: Bone,
    pub label: Placed,
}

pub(super) struct CauseLayout {
    pub cause: usize,
    pub bone: Bone,
    pub label: Placed,
    pub frame: Rect,
    pub subs: Vec<SubCause>,
}

pub(super) struct Layout {
    pub spine: Option<Segment>,
    pub head: Option<Head>,
    pub pairs: Vec<Vec<CauseLayout>>,
    pub label_size: f64,
    pub bounds: Rect,
}

/// `configNumber`: a number, or a string as `Number` reads it.
fn config_number(value: Option<&Value>) -> Option<f64> {
    let n = match value? {
        Value::Num(n) => *n,
        Value::Str(s) if !js_trim(s).is_empty() => js_to_number(s),
        _ => return None,
    };
    n.is_finite().then_some(n)
}

/// JavaScript's `Number(string)` for a non-blank string.
fn js_to_number(value: &str) -> f64 {
    let t = js_trim(value);
    let (sign, body) = match t.as_bytes().first() {
        Some(b'-') => (-1.0, &t[1..]),
        Some(b'+') => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    if t.len() > 2 && matches!(&t[..2], "0x" | "0X" | "0o" | "0O" | "0b" | "0B") {
        let radix = match t.as_bytes()[1] | 0x20 {
            b'x' => 16,
            b'o' => 8,
            _ => 2,
        };
        return u128::from_str_radix(&t[2..], radix).map_or(f64::NAN, |v| v as f64);
    }
    let valid = !body.is_empty()
        && body
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
        && body
            .bytes()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == b'.');
    if valid {
        return t.parse().unwrap_or(f64::NAN);
    }
    f64::NAN
}

/// `ishikawaUseMaxWidth`.
pub(super) fn use_max_width(ctx: &RenderContext<'_>) -> bool {
    ctx.config.flag("ishikawa.useMaxWidth").unwrap_or(true)
}

struct Measure<'c, 'a> {
    ctx: &'c RenderContext<'a>,
    always: bool,
}

impl Measure<'_, '_> {
    fn label(&self, text: &str, font: &FontKey, max_width: f64) -> MeasuredLabel {
        let source = label_source(text, false, self.always);
        layout_label(
            &source.text,
            font,
            max_width,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                keep_words: true,
                inline: Some(&self.ctx.inline),
                ..LabelOptions::default()
            },
        )
    }
}

/// A box of points, `pointsBox`, as min and max corners.
#[derive(Clone, Copy)]
struct Extent {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Extent {
    fn new() -> Self {
        Extent {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }

    fn point(&mut self, x: f64, y: f64) {
        self.x0 = js_min(self.x0, x);
        self.y0 = js_min(self.y0, y);
        self.x1 = js_max(self.x1, x);
        self.y1 = js_max(self.y1, y);
    }

    fn rect(&self) -> Rect {
        Rect::new(self.x0, self.y0, self.x1 - self.x0, self.y1 - self.y0)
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

fn grow(r: Rect, by: f64) -> Rect {
    Rect::new(r.x - by, r.y - by, r.width + 2.0 * by, r.height + 2.0 * by)
}

fn points_box(points: &[Point]) -> Rect {
    let mut e = Extent::new();
    for p in points {
        e.point(p.x, p.y);
    }
    e.rect()
}

fn segment_box(s: &Segment) -> Rect {
    points_box(&[Point { x: s.x1, y: s.y1 }, Point { x: s.x2, y: s.y2 }])
}

/// `quadBox`: the quadratic's box, its extremes included.
fn quad_box(p0: Point, c: Point, p2: Point) -> Rect {
    let mut points = vec![p0, p2];
    for axis in 0..2 {
        let get = |p: &Point| if axis == 0 { p.x } else { p.y };
        let den = get(&p0) - 2.0 * get(&c) + get(&p2);
        if den == 0.0 {
            continue;
        }
        let t = (get(&p0) - get(&c)) / den;
        if t > 0.0 && t < 1.0 {
            let at = |a: f64, b: f64, d: f64| {
                (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * b + t * t * d
            };
            points.push(Point {
                x: at(p0.x, c.x, p2.x),
                y: at(p0.y, c.y, p2.y),
            });
        }
    }
    points_box(&points)
}

fn label_rect(p: &Placed) -> Rect {
    Rect::new(p.x, p.y, p.width, p.height)
}

/// Lays out an ishikawa diagram in px.
pub(super) fn layout(model: &IshikawaModel, ctx: &RenderContext<'_>) -> Layout {
    let padding = config_number(ctx.config.at("ishikawa.diagramPadding"))
        .filter(|p| *p >= 0.0)
        .unwrap_or(DEFAULT_PADDING);
    let family = ctx.theme.value("fontFamily");
    let font_size = ctx.theme.number("fontSize");
    let head_font = FontKey {
        family: family.clone(),
        size: HEAD_FONT_SIZE,
        weight: HEAD_WEIGHT,
    };
    let label_font = FontKey {
        family,
        size: font_size,
        weight: LABEL_WEIGHT,
    };
    let measure = Measure {
        ctx,
        always: ctx.config.flag("markdownAlwaysOn") == Some(true),
    };
    let Some(effect) = &model.effect else {
        return Layout {
            spine: None,
            head: None,
            pairs: Vec::new(),
            label_size: font_size,
            bounds: grow(Rect::default(), padding),
        };
    };
    let (upper, lower) = side_lengths(model, font_size);
    let spine_y = upper.max(SPINE_BASE);
    let head_wrap = (EFFECT_WRAP * HEAD_FONT_SIZE) / WRAP_REFERENCE_SIZE;
    let head = place_head(measure.label(effect, &head_font, head_wrap), spine_y);
    let sub_wrap = (SUB_CAUSE_WRAP * font_size) / WRAP_REFERENCE_SIZE;
    let (sin, cos) = (jsmath::sin(angle()), jsmath::cos(angle()));
    let geo = Geo { sin, cos };

    let causes = &model.causes;
    let mut pairs = Vec::new();
    let mut spine_x = if causes.is_empty() { 0.0 } else { FIRST_PAIR_X };
    let mut p = 0;
    while p * 2 < causes.len() {
        let mut members: Vec<Member> = Vec::new();
        for index in [p * 2, p * 2 + 1] {
            let Some(&cause) = causes.get(index) else {
                continue;
            };
            let upper_side = is_upper(index);
            let text = measure.label(&model.arena[cause].text, &label_font, f64::INFINITY);
            let length = if upper_side { upper } else { lower };
            let leaf = model.arena[cause].causes.is_empty();
            members.push(geo.cause_bone(cause, upper_side, length, leaf, text, spine_x, spine_y));
        }
        let over = over_head(&members, &head);
        let mut laid = Vec::new();
        for mut member in members {
            member.shift(-over);
            laid.push(geo.place_cause(model, member, &measure, &label_font, sub_wrap));
        }
        let mut left = f64::INFINITY;
        for c in &laid {
            left = js_min(left, c.label.x);
            for s in &c.subs {
                left = js_min(left, s.label.x);
            }
        }
        pairs.push(laid);
        spine_x = left;
        p += 1;
    }
    let spine = Segment {
        x1: spine_x,
        y1: spine_y,
        x2: 0.0,
        y2: spine_y,
    };

    // drawnBoxes, then their union.
    let mut e = Extent::new();
    let mut add = |r: Rect| {
        e.point(r.x, r.y);
        e.point(r.x + r.width, r.y + r.height);
    };
    add(grow(segment_box(&spine), BONE_STROKE / 2.0));
    add(grow(
        quad_box(head.bottom, head.control, head.top),
        OUTLINE_STROKE / 2.0,
    ));
    add(label_rect(&head.label));
    let bone_boxes = |b: &Bone, add: &mut dyn FnMut(Rect)| {
        add(grow(segment_box(&b.seg), b.stroke / 2.0));
        add(points_box(&[b.arrow.tip, b.arrow.left, b.arrow.right]));
    };
    for pair in &pairs {
        for c in pair {
            bone_boxes(&c.bone, &mut add);
            add(grow(c.frame, OUTLINE_STROKE / 2.0));
            add(label_rect(&c.label));
            for s in &c.subs {
                bone_boxes(&s.bone, &mut add);
                add(label_rect(&s.label));
            }
        }
    }
    let bounds = grow(e.rect(), padding);
    Layout {
        spine: Some(spine),
        head: Some(head),
        pairs,
        label_size: font_size,
        bounds,
    }
}

/// `sideLengths`: (upper, lower).
fn side_lengths(model: &IshikawaModel, font_size: f64) -> (f64, f64) {
    let mut stats = [(0usize, 0usize); 2];
    for (i, &cause) in model.causes.iter().enumerate() {
        let side = &mut stats[usize::from(!is_upper(i))];
        let n = model.cause_count(&model.arena[cause].causes);
        side.0 += n;
        side.1 = side.1.max(n);
    }
    let total = stats[0].0 + stats[1].0;
    let share = |n: usize| {
        if total > 0 {
            SIDE_MIN.max(SIDE_POOL * (n as f64 / total as f64))
        } else {
            SPINE_BASE
        }
    };
    let slot = SLOT_FACTOR * font_size;
    let side = |s: (usize, usize)| js_max(share(s.0), s.1 as f64 * slot);
    (side(stats[0]), side(stats[1]))
}

/// `placeHead`.
fn place_head(text: MeasuredLabel, spine_y: f64) -> Head {
    let width = js_max(HEAD_MIN_WIDTH, text.width + HEAD_PAD_X);
    let height = js_max(HEAD_MIN_HEIGHT, text.height * HEAD_LINES + HEAD_PAD_Y);
    Head {
        top: Point {
            x: 0.0,
            y: spine_y - height / 2.0,
        },
        bottom: Point {
            x: 0.0,
            y: spine_y + height / 2.0,
        },
        control: Point {
            x: width * HEAD_CONTROL,
            y: spine_y,
        },
        label: Placed {
            x: (width - text.width) / 2.0 + HEAD_TEXT_NUDGE,
            y: spine_y - text.height / 2.0,
            width: text.width,
            height: text.height,
            text,
        },
    }
}

/// `placeLabel`: a label of `kind` placed by its text point.
fn place_label(text: MeasuredLabel, kind: &str, anchor: Point) -> Placed {
    let (width, height) = (text.width, text.height);
    let extra = js_max(0.0, height - text.line_height) / 2.0;
    let mut x = anchor.x - width;
    let mut y = anchor.y - height / 2.0;
    match kind {
        "cause" => x = anchor.x - width / 2.0,
        "up" => y = anchor.y - extra - text.baseline,
        "down" => y = anchor.y - extra,
        _ => {}
    }
    Placed {
        x,
        y,
        width,
        height,
        text,
    }
}

/// `arrowOf`.
fn arrow_of(s: &Segment, stroke: f64) -> Arrow {
    let tip = Point { x: s.x1, y: s.y1 };
    let len = jsmath::hypot(s.x2 - s.x1, s.y2 - s.y1);
    if len == 0.0 {
        return Arrow {
            tip,
            left: tip,
            right: tip,
        };
    }
    let size = ARROW_SIZE * stroke;
    let ux = (s.x2 - s.x1) / len;
    let uy = (s.y2 - s.y1) / len;
    let base = Point {
        x: tip.x + ux * size,
        y: tip.y + uy * size,
    };
    let px = (-uy * size) / 2.0;
    let py = (ux * size) / 2.0;
    Arrow {
        tip,
        left: Point {
            x: base.x + px,
            y: base.y + py,
        },
        right: Point {
            x: base.x - px,
            y: base.y - py,
        },
    }
}

fn bone(seg: Segment, stroke: f64) -> Bone {
    Bone {
        seg,
        stroke,
        arrow: arrow_of(&seg, stroke),
    }
}

/// A cause of a pair, with its bone and label.
struct Member {
    cause: usize,
    upper: bool,
    seg: Segment,
    dy: f64,
    label: Placed,
    frame: Rect,
}

impl Member {
    fn shift(&mut self, dx: f64) {
        if dx == 0.0 {
            return;
        }
        self.seg.x1 += dx;
        self.seg.x2 += dx;
        self.label.x += dx;
        self.frame.x += dx;
    }
}

/// `overHead`.
fn over_head(members: &[Member], head: &Head) -> f64 {
    let mut over = 0.0_f64;
    for m in members {
        let b = m.frame;
        if b.y < head.bottom.y && b.y + b.height > head.top.y {
            over = js_max(over, b.x + b.width);
        }
    }
    over
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// A descendant in v12's `flattenTree` order.
struct Entry {
    cause: usize,
    depth: usize,
    parent: Option<usize>,
}

struct Geo {
    sin: f64,
    cos: f64,
}

impl Geo {
    /// `causeBone` (with the spine fix).
    #[allow(clippy::too_many_arguments)]
    fn cause_bone(
        &self,
        cause: usize,
        upper: bool,
        length: f64,
        leaf: bool,
        text: MeasuredLabel,
        x: f64,
        y: f64,
    ) -> Member {
        let dir = if upper { -1.0 } else { 1.0 };
        let v12_len = length * if leaf { LEAF_FACTOR } else { 1.0 };
        let clear = (text.height / 2.0 + BOX_PAD_Y - LABEL_OFFSET) / self.sin;
        let line_len = js_max(v12_len, clear);
        let dy = self.sin * line_len * dir;
        let seg = Segment {
            x1: x,
            y1: y,
            x2: x - self.cos * line_len,
            y2: y + dy,
        };
        let label = place_label(
            text,
            "cause",
            Point {
                x: seg.x2,
                y: seg.y2 + LABEL_OFFSET * dir,
            },
        );
        let frame = Rect::new(
            label.x - BOX_PAD_X,
            label.y - BOX_PAD_Y,
            label.width + 2.0 * BOX_PAD_X,
            label.height + 2.0 * BOX_PAD_Y,
        );
        Member {
            cause,
            upper,
            seg,
            dy,
            label,
            frame,
        }
    }

    /// `placeCause`: the cause's bone, its boxed label and its sub-causes.
    fn place_cause(
        &self,
        model: &IshikawaModel,
        member: Member,
        measure: &Measure<'_, '_>,
        font: &FontKey,
        wrap: f64,
    ) -> CauseLayout {
        let Member {
            cause,
            upper,
            seg,
            dy,
            label,
            frame,
        } = member;
        let dir = if upper { -1.0 } else { 1.0 };
        let (entries, slots) = flatten(model, cause, upper);
        let count = entries.len() as f64;
        let slot_y = |slot: usize| seg.y1 + dy * ((slot as f64 + 1.0) / (count + 1.0));
        // Each parent bone: its segment, child count and how many odd children are placed.
        let mut cause_parent = (seg, model.arena[cause].causes.len(), 0usize);
        let mut parents: Vec<Option<(Segment, usize, usize)>> = vec![None; entries.len()];
        let odd_kind = if upper { "up" } else { "down" };
        let mut subs = Vec::with_capacity(entries.len());
        for (i, entry) in entries.iter().enumerate() {
            let y = slot_y(slots[i]);
            let child_count = model.arena[entry.cause].causes.len();
            let parent = match entry.parent {
                None => &mut cause_parent,
                Some(p) => parents[p].as_mut().expect("a parent precedes its children"),
            };
            let from = parent.0;
            let (sub, kind) = if entry.depth % 2 == 0 {
                let reach_y = from.y2 - from.y1;
                let x0 = lerp(
                    from.x1,
                    from.x2,
                    if reach_y != 0.0 {
                        (y - from.y1) / reach_y
                    } else {
                        0.5
                    },
                );
                let len = if child_count > 0 {
                    BONE_BASE + child_count as f64 * BONE_PER_CHILD
                } else {
                    BONE_STUB
                };
                (
                    Segment {
                        x1: x0,
                        y1: y,
                        x2: x0 - len,
                        y2: y,
                    },
                    "align",
                )
            } else {
                let nth = parent.2;
                parent.2 += 1;
                let n = parent.1 as f64;
                let x0 = lerp(from.x1, from.x2, (n - nth as f64) / (n + 1.0));
                (
                    Segment {
                        x1: x0,
                        y1: from.y1,
                        x2: x0 - self.cos * ((y - from.y1) / (self.sin * dir)),
                        y2: y,
                    },
                    odd_kind,
                )
            };
            if child_count > 0 {
                parents[i] = Some((sub, child_count, 0));
            }
            let text = measure.label(&model.arena[entry.cause].text, font, wrap);
            subs.push(SubCause {
                cause: entry.cause,
                kind,
                bone: bone(sub, SUB_BONE_STROKE),
                label: place_label(text, kind, Point { x: sub.x2, y }),
            });
        }
        CauseLayout {
            cause,
            bone: bone(seg, BONE_STROKE),
            label,
            frame,
            subs,
        }
    }
}

/// v12 `flattenTree`: one entry per descendant (depth from 2), each sibling list reversed on the
/// upper side, and each entry's slot along the cause's bone.
fn flatten(model: &IshikawaModel, cause: usize, upper: bool) -> (Vec<Entry>, Vec<usize>) {
    struct List {
        nodes: Vec<usize>,
        at: usize,
        owner: Option<usize>,
        depth: usize,
    }
    let ordered = |nodes: &[usize]| -> Vec<usize> {
        let mut v = nodes.to_vec();
        if upper {
            v.reverse();
        }
        v
    };
    let mut entries = Vec::new();
    let mut slots: Vec<usize> = Vec::new();
    let mut next = 0;
    let mut stack = vec![List {
        nodes: ordered(&model.arena[cause].causes),
        at: 0,
        owner: None,
        depth: 2,
    }];
    while let Some(list) = stack.last_mut() {
        let Some(&child) = list.nodes.get(list.at) else {
            let list = stack.pop().expect("a list is open");
            if list.depth % 2 == 0 {
                if let Some(owner) = list.owner {
                    slots[owner] = next;
                    next += 1;
                }
            }
            continue;
        };
        list.at += 1;
        let (depth, owner) = (list.depth, list.owner);
        let index = entries.len();
        entries.push(Entry {
            cause: child,
            depth,
            parent: owner,
        });
        slots.push(0);
        let flat = depth % 2 == 0;
        if flat {
            slots[index] = next;
            next += 1;
        }
        let children = &model.arena[child].causes;
        if !children.is_empty() {
            stack.push(List {
                nodes: ordered(children),
                at: 0,
                owner: Some(index),
                depth: depth + 1,
            });
        } else if !flat {
            slots[index] = next;
            next += 1;
        }
    }
    (entries, slots)
}
