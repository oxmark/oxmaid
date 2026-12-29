//! Where each C4 relation's label goes (D455): measured after routing, then placed along its
//! line where it covers least of what it should keep off (shapes, arrowheads, boundary
//! headers, the frames' borders, the labels placed before it, the other relations' lines).
//!
//! Ports `packages/diagram-c4/src/layout/labels.ts`. In SVG output labels are drawn as edge-label
//! tags, in text output as plain text (`tags` off).

use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::text::style;

use super::layout::{relation_label_text, relation_techn_text, Measured, Part, Setup, M};
use super::pairs::{Place, Stagger};
use super::route::{hypot, line_of, Route, Work};
use super::shapes::{hit_rect, Sides};
use super::{C4Model, Relation};

/// What measuring a relation's label reads (`LabelSetup`).
pub(crate) struct LabelSetup<'a, 'c> {
    pub model: &'a C4Model,
    pub setup: &'a Setup<'c>,
    /// The room a label's box adds round its texts (`labelPatch`), across and down.
    pub label_room: (f64, f64),
}

/// A relation's label and `[techn]` measured, and the size of the tag round them.
#[derive(Debug, Clone)]
pub(crate) struct MeasuredTag {
    pub label: Option<Measured>,
    pub techn: Option<Measured>,
    pub lw: f64,
    pub lh: f64,
}

/// `measureLabel`: wrapped at `room` when every text wraps; none when it has neither text.
pub(crate) fn measure_label(
    s: &LabelSetup<'_, '_>,
    index: usize,
    room: f64,
) -> Option<MeasuredTag> {
    let rel = &s.model.relations[index];
    let config = &s.setup.config;
    let font = &s.setup.fonts.message;
    let wrap = if config.wrap_all { room } else { f64::INFINITY };
    let label = s
        .setup
        .texts
        .measure(&relation_label_text(s.model, rel, index), font, wrap, 0);
    let techn =
        relation_techn_text(rel).and_then(|t| s.setup.texts.measure(&t, font, wrap, style::ITALIC));
    if label.is_none() && techn.is_none() {
        return None;
    }
    let w = |m: &Option<Measured>| m.as_ref().map_or(0.0, |m| m.text.width);
    let h = |m: &Option<Measured>| m.as_ref().map_or(0.0, |m| m.text.height);
    Some(MeasuredTag {
        lw: js_max(w(&label), w(&techn)) + s.label_room.0,
        lh: h(&label) + h(&techn) + s.label_room.1,
        label,
        techn,
    })
}

/// `tagEndClear`.
pub(crate) fn tag_end_clear() -> f64 {
    M::ARROW + M::TAG_CLEAR + M::TAG_SLACK
}

/// `tagStepOf`: a one-line tag's height and a `besideGap` either side.
pub(crate) fn tag_step_of(s: &LabelSetup<'_, '_>) -> f64 {
    s.setup
        .texts
        .measure(
            &[Part::Fixed("X".to_string())],
            &s.setup.fonts.message,
            f64::INFINITY,
            0,
        )
        .map_or(0.0, |m| {
            m.text.height + s.label_room.1 + 2.0 * M::BESIDE_GAP
        })
}

/// `stepFor`.
pub(crate) fn step_for(base: f64, measured: Option<&MeasuredTag>) -> f64 {
    js_max(base, measured.map_or(0.0, |m| m.lh) + 2.0 * M::BESIDE_GAP)
}

/// What a label should not cover, as x0, y0, x1, y1 runs (`Taken`).
pub(crate) struct Taken<'w> {
    boxes: Vec<f64>,
    work: &'w Work,
}

impl<'w> Taken<'w> {
    pub(crate) fn new(work: &'w Work) -> Taken<'w> {
        Taken {
            boxes: Vec::new(),
            work,
        }
    }

    pub(crate) fn add(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.boxes.extend_from_slice(&[x0, y0, x1, y1]);
    }

    pub(crate) fn around(&mut self, x: f64, y: f64, r: f64) {
        self.add(x - r, y - r, x + r, y + r);
    }

    /// A frame's border: its four sides, each a strip `half` either side of the line.
    pub(crate) fn border(&mut self, b: &super::shapes::Rect, half: f64) {
        let (x, y) = (b.x, b.y);
        let (x1, y1) = (x + b.width, y + b.height);
        self.add(x - half, y - half, x1 + half, y + half);
        self.add(x - half, y1 - half, x1 + half, y1 + half);
        self.add(x - half, y + half, x + half, y1 - half);
        self.add(x1 - half, y + half, x1 + half, y1 - half);
    }

    /// The area of the box that is taken.
    pub(crate) fn covered(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
        self.work.charge(self.boxes.len() as f64 / 4.0);
        let mut area = 0.0;
        for t in self.boxes.chunks_exact(4) {
            let w = js_min(x1, t[2]) - js_max(x0, t[0]);
            if w <= 0.0 {
                continue;
            }
            let h = js_min(y1, t[3]) - js_max(y0, t[1]);
            if h > 0.0 {
                area += w * h;
            }
        }
        area
    }
}

/// Every relation's line, with the index of the relation each stretch is part of (`Lines`).
pub(crate) struct Lines<'w> {
    runs: Vec<f64>,
    owners: Vec<usize>,
    work: &'w Work,
}

impl<'w> Lines<'w> {
    pub(crate) fn new(work: &'w Work) -> Lines<'w> {
        Lines {
            runs: Vec::new(),
            owners: Vec::new(),
            work,
        }
    }

    pub(crate) fn add(&mut self, owner: usize, line: &[f64]) {
        let mut i = 2;
        while i + 1 < line.len() {
            self.runs
                .extend_from_slice(&[line[i - 2], line[i - 1], line[i], line[i + 1]]);
            self.owners.push(owner);
            i += 2;
        }
    }

    /// How many stretches of relations other than `own` clip the box.
    fn through(&self, own: usize, b: &Sides) -> usize {
        self.work.charge(self.owners.len() as f64);
        let mut count = 0;
        for (k, &owner) in self.owners.iter().enumerate() {
            if owner == own {
                continue;
            }
            let t = &self.runs[4 * k..4 * k + 4];
            if hit_rect(b, (t[0], t[1]), (t[2] - t[0], t[3] - t[1])) <= 1.0 {
                count += 1;
            }
        }
        count
    }
}

/// What a label keeps off while it is placed (`Keep`).
pub(crate) struct Keep<'k, 'w> {
    pub taken: &'k mut Taken<'w>,
    pub blocked: &'k mut Taken<'w>,
    pub borders: Option<&'k Taken<'w>>,
    pub heads: &'k [f64],
    pub lines: &'k Lines<'w>,
    pub own: usize,
    pub work: &'w Work,
    /// Labels are drawn as tags, which sit on their lines.
    pub tags: bool,
}

/// A relation's label and `[techn]`, and where their box goes (`LabelSpot`).
pub(crate) struct Spot {
    pub label: Option<Measured>,
    pub techn: Option<Measured>,
    pub cx: f64,
    pub top: f64,
    pub lw: f64,
    pub lh: f64,
}

fn offset(v: Option<f64>) -> f64 {
    match v {
        Some(v) if v != 0.0 && !v.is_nan() => js_max(-M::MAX_OFFSET, js_min(M::MAX_OFFSET, v)),
        _ => 0.0,
    }
}

fn moved_by_author(rel: &Relation) -> bool {
    let truthy = |v: Option<f64>| v.is_some_and(|v| v != 0.0 && !v.is_nan());
    truthy(rel.offset_x) || truthy(rel.offset_y)
}

/// `forbiddenParts`: what is not the frames' borders, and what is.
fn forbidden_parts(keep: &Keep<'_, '_>, b: &Sides) -> (f64, f64) {
    let border = keep
        .borders
        .map_or(0.0, |t| t.covered(b.x0, b.y0, b.x1, b.y1));
    let mut area = keep.blocked.covered(b.x0, b.y0, b.x1, b.y1);
    let h = keep.heads;
    keep.work.charge(h.len() as f64 / 2.0);
    for p in h.chunks_exact(2) {
        let w = js_min(b.x1, p[0] + M::ARROW) - js_max(b.x0, p[0] - M::ARROW);
        let t = js_min(b.y1, p[1] + M::ARROW) - js_max(b.y0, p[1] - M::ARROW);
        if w > 0.0 && t > 0.0 {
            area += w * t;
        }
    }
    (area, border)
}

/// `placeLabel`.
pub(crate) fn place_label(
    rel: &Relation,
    r: &Route,
    measured: Option<MeasuredTag>,
    keep: Option<Keep<'_, '_>>,
    place: Option<&Place>,
) -> Spot {
    let Some(MeasuredTag {
        label,
        techn,
        lw,
        lh,
    }) = measured
    else {
        return Spot {
            label: None,
            techn: None,
            cx: r.x0,
            top: r.y0,
            lw: 0.0,
            lh: 0.0,
        };
    };
    let mut keep = keep;
    let spot = spot_of(rel, r, lw, lh, keep.as_ref(), place);
    let cx = r.x0 + (r.x1 - r.x0) * spot.at + spot.dx;
    let top = r.y0 + (r.y1 - r.y0) * spot.at + spot.dy - lh / 2.0;
    if let Some(k) = keep.as_mut() {
        k.taken.add(cx - lw / 2.0, top, cx + lw / 2.0, top + lh);
        if k.tags {
            k.blocked.add(cx - lw / 2.0, top, cx + lw / 2.0, top + lh);
        }
    }
    Spot {
        label,
        techn,
        cx,
        top,
        lw,
        lh,
    }
}

/// Where a label goes: `at` along its stretch, `dx`, `dy` off it (`Clearest`).
#[derive(Debug, Clone, Copy)]
struct Clearest {
    at: f64,
    dx: f64,
    dy: f64,
    crowded: bool,
}

/// `spotOf` (the crowded flag it adds at the end changes no place, so it is left out).
fn spot_of(
    rel: &Relation,
    r: &Route,
    lw: f64,
    lh: f64,
    keep: Option<&Keep<'_, '_>>,
    place: Option<&Place>,
) -> Clearest {
    let beside = r.nx.abs() * (lw / 2.0) + r.ny.abs() * (lh / 2.0) + M::BESIDE_GAP;
    let aside = if r.lean != 0.0 && !r.lean.is_nan() {
        js_max(0.0, js_min(r.lean, beside - M::LEAN_SLACK))
    } else {
        beside
    };
    let online = (r.nx * aside, r.ny * aside);
    let given = (
        online.0 + offset(rel.offset_x),
        online.1 + offset(rel.offset_y),
    );
    let Some(keep) = keep else {
        return Clearest {
            at: M::SLIDE[0],
            dx: given.0,
            dy: given.1,
            crowded: false,
        };
    };
    let end = if moved_by_author(rel) {
        None
    } else {
        place.and_then(|p| p.stagger)
    };
    if let Some(s) = staggered_spot(r, lw, lh, keep, end) {
        return s;
    }
    across_borders(&Input {
        r,
        lw,
        lh,
        given,
        online,
        keep,
    })
}

struct Input<'a, 'k, 'w> {
    r: &'a Route,
    lw: f64,
    lh: f64,
    given: (f64, f64),
    online: (f64, f64),
    keep: &'a Keep<'k, 'w>,
}

/// `acrossBorders`.
fn across_borders(input: &Input<'_, '_, '_>) -> Clearest {
    let (spot, across) = SpotSearch::run(input);
    let reach = js_min(input.lw, input.lh) / 2.0;
    let off = away_from_line(input, &spot);
    let Some(across) = across else {
        return spot;
    };
    if !spot.crowded && off <= reach {
        return spot;
    }
    if across.crowded || (spot.at == across.at && spot.dx == across.dx && spot.dy == across.dy) {
        return spot;
    }
    let farther = off > away_from_line(input, &across) + reach;
    if spot.crowded || farther {
        Clearest {
            crowded: true,
            ..across
        }
    } else {
        spot
    }
}

fn away_from_line(input: &Input<'_, '_, '_>, spot: &Clearest) -> f64 {
    let b = box_of(input.r, spot.at, spot.dx, spot.dy, input.lw, input.lh);
    distance_to_line(input.r, (b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
}

fn distance_to_line(r: &Route, x: f64, y: f64) -> f64 {
    let line = line_of(&r.points, r.controls.as_deref());
    let mut least = f64::INFINITY;
    let mut i = 2;
    while i + 1 < line.len() {
        least = js_min(least, to_segment(x, y, &line[i - 2..i + 2]));
        i += 2;
    }
    least
}

fn to_segment(x: f64, y: f64, s: &[f64]) -> f64 {
    let (px, py, qx, qy) = (s[0], s[1], s[2], s[3]);
    let (dx, dy) = (qx - px, qy - py);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        js_max(0.0, js_min(1.0, ((x - px) * dx + (y - py) * dy) / len2))
    } else {
        0.0
    };
    hypot(x - (px + t * dx), y - (py + t * dy))
}

/// `staggeredSpot`.
fn staggered_spot(
    r: &Route,
    lw: f64,
    lh: f64,
    keep: &Keep<'_, '_>,
    end: Option<Stagger>,
) -> Option<Clearest> {
    let end = end?;
    let (dx, dy) = (r.x1 - r.x0, r.y1 - r.y0);
    let len = hypot(dx, dy);
    let t = (tag_end_clear() + (dx.abs() * lw + dy.abs() * lh) / len / 2.0) / len;
    if t > 0.5 || t.is_nan() {
        return None;
    }
    let at = if end == Stagger::Start { t } else { 1.0 - t };
    let b = box_of(r, at, 0.0, 0.0, lw, lh);
    let clear = forbidden(keep, &b) == 0.0
        && keep.taken.covered(b.x0, b.y0, b.x1, b.y1) == 0.0
        && keep.lines.through(keep.own, &b) == 0;
    clear.then_some(Clearest {
        at,
        dx: 0.0,
        dy: 0.0,
        crowded: false,
    })
}

fn forbidden(keep: &Keep<'_, '_>, b: &Sides) -> f64 {
    let (rest, border) = forbidden_parts(keep, b);
    rest + border
}

fn box_of(r: &Route, at: f64, dx: f64, dy: f64, lw: f64, lh: f64) -> Sides {
    let x = r.x0 + (r.x1 - r.x0) * at + dx;
    let y = r.y0 + (r.y1 - r.y0) * at + dy;
    Sides {
        x0: x - lw / 2.0,
        y0: y - lh / 2.0,
        x1: x + lw / 2.0,
        y1: y + lh / 2.0,
    }
}

/// One measure the search judges the spots by (`Judge`).
struct Judge {
    borders: bool,
    best: (f64, f64, f64),
    least: f64,
    worst: f64,
    crossed: usize,
    clear: bool,
    open: bool,
}

impl Judge {
    fn new(borders: bool, start: (f64, f64, f64)) -> Judge {
        Judge {
            borders,
            best: start,
            least: f64::INFINITY,
            worst: f64::INFINITY,
            crossed: 0,
            clear: false,
            open: true,
        }
    }

    fn taking(&self) -> bool {
        self.open && !self.clear
    }

    fn worse(&self, bad: f64) -> bool {
        bad > self.worst || (bad == self.worst && bad > 0.0)
    }

    fn offer(&mut self, spot: (f64, f64, f64), bad: f64, lines: usize, cost: f64) {
        if bad < self.worst || cost < self.least {
            self.worst = bad;
            self.least = cost;
            self.crossed = lines;
            self.best = spot;
        }
        if bad == 0.0 && cost == 0.0 {
            self.clear = true;
        }
    }

    fn worth_stepping(&self, k: usize, split: f64, step: f64) -> bool {
        (k as f64) < M::BESIDE_STEPS * split && (self.worst > 0.0 || k as f64 * step < self.least)
    }

    fn result(&self) -> Clearest {
        Clearest {
            at: self.best.0,
            dx: self.best.1,
            dy: self.best.2,
            crowded: self.worst > 0.0 || self.crossed > 0,
        }
    }
}

/// The search `clearest` runs (`SpotSearch`).
struct SpotSearch<'i, 'a, 'k, 'w> {
    input: &'i Input<'a, 'k, 'w>,
    judges: Vec<Judge>,
    per_line: f64,
    ons: Vec<(f64, f64)>,
    nx: f64,
    ny: f64,
    half: f64,
    depth: f64,
    ax: f64,
    ay: f64,
}

impl<'i, 'a, 'k, 'w> SpotSearch<'i, 'a, 'k, 'w> {
    /// `clearest`: the spot with the borders, and, when there are borders, without them.
    fn run(input: &'i Input<'a, 'k, 'w>) -> (Clearest, Option<Clearest>) {
        let (lw, lh, given) = (input.lw, input.lh, input.given);
        let start = (M::SLIDE[0], given.0, given.1);
        let judges = if input.keep.borders.is_some() {
            vec![Judge::new(true, start), Judge::new(false, start)]
        } else {
            vec![Judge::new(true, start)]
        };
        // `onLineOffsets`.
        let tags = input.keep.tags;
        let mut ons = vec![given];
        if given != input.online {
            ons.push(input.online);
        }
        if tags && !ons.iter().any(|&(x, y)| x == 0.0 && y == 0.0) {
            ons.push((0.0, 0.0));
        }
        // `besideFrame`.
        let r = input.r;
        let len = hypot(r.x1 - r.x0, r.y1 - r.y0);
        let (nx, ny) = if len > 0.0 {
            (-(r.y1 - r.y0) / len, (r.x1 - r.x0) / len)
        } else {
            (0.0, 1.0)
        };
        let mut s = SpotSearch {
            input,
            judges,
            per_line: M::LINE_COVER * lw * lh,
            ons,
            nx,
            ny,
            half: nx.abs() * (lw / 2.0) + ny.abs() * (lh / 2.0) + M::BESIDE_GAP,
            depth: nx.abs() * lw + ny.abs() * lh,
            ax: given.0 - input.online.0,
            ay: given.1 - input.online.1,
        };
        s.pass(M::SLIDE, 1.0, tags);
        for j in &mut s.judges {
            j.open = j.worst > 0.0 || j.crossed > 0 || tags;
        }
        if s.judges.iter().any(Judge::taking) {
            let split = if tags { M::TAG_SPLIT } else { M::FINE_SPLIT };
            s.pass(M::FINE_SLIDE, split, false);
        }
        (s.judges[0].result(), s.judges.get(1).map(Judge::result))
    }

    fn settled(&self) -> bool {
        !self.judges.iter().any(Judge::taking)
    }

    fn pass(&mut self, slides: &[f64], split: f64, finer: bool) {
        if self.on_line(slides) || (finer && self.on_line(M::FINE_SLIDE)) {
            return;
        }
        self.beside(slides, split);
    }

    fn on_line(&mut self, slides: &[f64]) -> bool {
        for k in 0..self.ons.len() {
            let (px, py) = self.ons[k];
            if self.try_at(slides, px, py, 0.0) {
                return true;
            }
        }
        false
    }

    fn beside(&mut self, slides: &[f64], split: f64) {
        let step = (M::BESIDE_STEP_COST * self.per_line) / split;
        let mut k = 0;
        while self.step_out(k, split, step) {
            for side in [1.0, -1.0] {
                let d = side * (self.half + (k as f64 * self.depth) / split);
                let (px, py) = (self.ax + self.nx * d, self.ay + self.ny * d);
                if self.try_at(slides, px, py, k as f64 / split) {
                    return;
                }
            }
            k += 1;
        }
    }

    fn step_out(&mut self, k: usize, split: f64, step: f64) -> bool {
        for j in &mut self.judges {
            if j.taking() && !j.worth_stepping(k, split, step) {
                j.open = false;
            }
        }
        !self.settled()
    }

    fn try_at(&mut self, slides: &[f64], px: f64, py: f64, away: f64) -> bool {
        slides.iter().any(|&t| self.try_one(t, px, py, away))
    }

    fn try_one(&mut self, t: f64, px: f64, py: f64, away: f64) -> bool {
        let input = self.input;
        let b = box_of(input.r, t, px, py, input.lw, input.lh);
        let (rest, border) = forbidden_parts(input.keep, &b);
        let bads: Vec<f64> = self
            .judges
            .iter()
            .map(|j| {
                let bad = rest + if j.borders { border } else { 0.0 };
                if j.taking() && !j.worse(bad) {
                    bad
                } else {
                    -1.0
                }
            })
            .collect();
        if bads.iter().all(|&b| b < 0.0) {
            return false;
        }
        let (lines, cost) = if bads.contains(&0.0) {
            let keep = input.keep;
            let lines = keep.lines.through(keep.own, &b);
            let cover = keep.taken.covered(b.x0, b.y0, b.x1, b.y1);
            (
                lines,
                cover + (lines as f64 + away * M::BESIDE_STEP_COST) * self.per_line,
            )
        } else {
            (0, f64::INFINITY)
        };
        let spot = (t, px, py);
        for (j, &bad) in self.judges.iter_mut().zip(&bads) {
            if bad > 0.0 {
                j.offer(spot, bad, 0, f64::INFINITY);
            } else if bad == 0.0 {
                j.offer(spot, 0.0, lines, cost);
            }
        }
        self.settled()
    }
}
