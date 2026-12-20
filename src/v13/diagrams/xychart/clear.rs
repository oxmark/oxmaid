//! Collision avoidance for bar data labels and line point labels. Ports
//! `src/layout/clear.ts` of `@mermaid-js/diagram-xychart` and the Liang–Barsky clip of
//! `shared/src/layout/segment-clip.ts`.

use std::collections::HashMap;

use super::layout::{place, Anchor, Bar, Baseline, Measured, Point, Segment, XyText};
use crate::v13::diagrams::chart_kit::{js_max, js_min};
use crate::v13::shared::layout::Rect;

const DATA_LABEL_MARGIN: f64 = 10.0;
const LABEL_CLEARANCE: f64 = 4.0;
const LABEL_NUDGE_STEP: f64 = 4.0;
const LABEL_MAX_NUDGE_STEPS: f64 = 32.0;
const LABEL_GRID_MIN_CELL: f64 = 24.0;
const LABEL_GRID_CELL_CAP: usize = 16;
const LABEL_GRID_MAX_SPAN: i64 = 32;
const POINT_LABEL_OFFSET: f64 = 10.0;
const POINT_LABEL_STEP: f64 = 12.0;

/// A drawn line segment (or a single point's dot) with its half stroke width.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LineObstacle {
    segment: Segment,
    half_stroke: f64,
    a: Point,
    b: Point,
}

/// A line point and its measured label, before collision resolution.
pub(crate) struct Pending {
    pub point: Point,
    pub measured: Measured,
}

/// `lineObstacles`.
pub(crate) fn line_obstacles(runs: &[Vec<Point>], stroke_width: f64) -> Vec<LineObstacle> {
    let half_stroke = stroke_width / 2.0;
    let mut out = Vec::new();
    for run in runs {
        if run.len() == 1 {
            let p = run[0];
            out.push(LineObstacle {
                segment: Segment {
                    x1: p.x,
                    y1: p.y,
                    x2: p.x,
                    y2: p.y,
                },
                half_stroke,
                a: p,
                b: p,
            });
            continue;
        }
        for w in run.windows(2) {
            let (a, b) = (w[0], w[1]);
            out.push(LineObstacle {
                segment: Segment {
                    x1: a.x,
                    y1: a.y,
                    x2: b.x,
                    y2: b.y,
                },
                half_stroke,
                a,
                b,
            });
        }
    }
    out
}

fn boxes_overlap(a: &Rect, b: &Rect, gap: f64) -> bool {
    a.x - gap < b.x + b.width
        && a.x + a.width + gap > b.x
        && a.y - gap < b.y + b.height
        && a.y + a.height + gap > b.y
}

fn fits_within(inner: &Rect, outer: &Rect) -> bool {
    inner.x >= outer.x
        && inner.x + inner.width <= outer.x + outer.width
        && inner.y >= outer.y
        && inner.y + inner.height <= outer.y + outer.height
}

/// `clipSegment`: whether the segment `s` meets the closed box `[x0, x1] × [y0, y1]`.
fn clip_segment(s: &Segment, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> bool {
    let (px, py) = (s.x1, s.y1);
    let (dx, dy) = (s.x2 - s.x1, s.y2 - s.y1);
    let mut enter = 0.0;
    let mut leave = 1.0;
    for (d, room) in [(-dx, px - x0), (dx, x1 - px), (-dy, py - y0), (dy, y1 - py)] {
        if d == 0.0 {
            if room < 0.0 {
                return false;
            }
        } else if d < 0.0 {
            enter = js_max(enter, room / d);
        } else {
            leave = js_min(leave, room / d);
        }
    }
    enter <= leave
}

fn segment_hits_rect(s: &Segment, r: &Rect, pad: f64) -> bool {
    clip_segment(
        s,
        (
            r.x - pad,
            r.y - pad,
            r.x + r.width + pad,
            r.y + r.height + pad,
        ),
    )
}

fn same_point(a: Point, b: Point) -> bool {
    a.x == b.x && a.y == b.y
}

fn line_bounds(l: &LineObstacle) -> Rect {
    let pad = l.half_stroke + LABEL_CLEARANCE;
    let s = &l.segment;
    let x0 = js_min(s.x1, s.x2) - pad;
    let y0 = js_min(s.y1, s.y2) - pad;
    let x1 = js_max(s.x1, s.x2) + pad;
    let y1 = js_max(s.y1, s.y2) + pad;
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// `ObstacleGrid`: a bounded 1D grid along the category axis.
pub(crate) struct Grid<T> {
    start: f64,
    cell: f64,
    horizontal: bool,
    buckets: HashMap<i64, Vec<usize>>,
    overflow: Vec<usize>,
    items: Vec<T>,
}

impl<T> Grid<T> {
    pub(crate) fn new(plot: Rect, horizontal: bool, expected: usize) -> Self {
        let span = if horizontal { plot.height } else { plot.width };
        Grid {
            start: if horizontal { plot.y } else { plot.x },
            cell: js_max(LABEL_GRID_MIN_CELL, span / js_max(1.0, expected as f64)),
            horizontal,
            buckets: HashMap::new(),
            overflow: Vec::new(),
            items: Vec::new(),
        }
    }

    fn range(&self, r: &Rect, pad: f64) -> (i64, i64) {
        let (lo, size) = if self.horizontal {
            (r.y, r.height)
        } else {
            (r.x, r.width)
        };
        let c0 = ((lo - pad - self.start) / self.cell).floor();
        let c1 = ((lo + size + pad - self.start) / self.cell).floor();
        (c0 as i64, c1 as i64)
    }

    pub(crate) fn add(&mut self, item: T, bx: Rect) {
        let (c0, c1) = self.range(&bx, 0.0);
        let k = self.items.len();
        self.items.push(item);
        if c1.saturating_sub(c0).saturating_add(1) > LABEL_GRID_MAX_SPAN {
            if self.overflow.len() < LABEL_GRID_CELL_CAP {
                self.overflow.push(k);
            }
            return;
        }
        for c in c0..=c1 {
            let bucket = self.buckets.entry(c).or_default();
            if bucket.len() < LABEL_GRID_CELL_CAP {
                bucket.push(k);
            }
        }
    }

    /// The items whose cells `bx` (inflated by `pad`) reaches, each once.
    fn query(&self, bx: &Rect, pad: f64) -> Vec<&T> {
        let mut seen: Vec<usize> = self.overflow.clone();
        let (c0, c1) = self.range(bx, pad);
        let limit = c1.min(c0.saturating_add(LABEL_GRID_MAX_SPAN));
        let mut c = c0;
        while c <= limit {
            if let Some(b) = self.buckets.get(&c) {
                seen.extend_from_slice(b);
            }
            c += 1;
        }
        seen.sort_unstable();
        seen.dedup();
        seen.into_iter().map(|k| &self.items[k]).collect()
    }
}

/// `CollisionIndex`.
pub(crate) struct CollisionIndex {
    lines: Grid<LineObstacle>,
    boxes: Grid<Rect>,
    has_lines: bool,
    has_boxes: bool,
}

impl CollisionIndex {
    pub(crate) fn new(
        plot: Rect,
        horizontal: bool,
        lines: &[LineObstacle],
        expected: usize,
    ) -> Self {
        let mut g = Grid::new(plot, horizontal, lines.len());
        for l in lines {
            g.add(*l, line_bounds(l));
        }
        CollisionIndex {
            lines: g,
            boxes: Grid::new(plot, horizontal, expected),
            has_lines: !lines.is_empty(),
            has_boxes: false,
        }
    }

    pub(crate) fn add_box(&mut self, b: Rect) {
        self.boxes.add(b, b);
        self.has_boxes = true;
    }
}

/// Hits: primary (bars, other labels, other lines) and own incident segments.
#[derive(Clone, Copy)]
struct Score {
    primary: usize,
    incident: usize,
}

fn score_box(index: &CollisionIndex, bx: &Rect, own: Option<Point>) -> Score {
    let (mut primary, mut incident) = (0, 0);
    if index.has_lines {
        for l in index.lines.query(bx, LABEL_CLEARANCE) {
            let is_own = own.is_some_and(|p| same_point(l.a, p) || same_point(l.b, p));
            let pad = if is_own {
                l.half_stroke
            } else {
                l.half_stroke + LABEL_CLEARANCE
            };
            if !segment_hits_rect(&l.segment, bx, pad) {
                continue;
            }
            if is_own {
                incident += 1;
            } else {
                primary += 1;
            }
        }
    }
    if index.has_boxes {
        for b in index.boxes.query(bx, LABEL_CLEARANCE) {
            if boxes_overlap(bx, b, LABEL_CLEARANCE) {
                primary += 1;
            }
        }
    }
    Score { primary, incident }
}

/// `BarLabelPlaceInput`.
pub(crate) struct BarLabelInput<'a> {
    pub measured: &'a Measured,
    pub bar: Bar,
    pub horizontal: bool,
    pub tip_reversed: bool,
    pub prefer_outside: bool,
    pub force_outside: bool,
    pub plot: Rect,
    pub index: &'a CollisionIndex,
    pub later_bars: Option<&'a Grid<Rect>>,
}

fn place_bar_label(
    s: &BarLabelInput<'_>,
    offset: f64,
    outside: bool,
    mark: Option<bool>,
) -> XyText {
    let (m, bar) = (s.measured, s.bar);
    let dir = if outside { 1.0 } else { -1.0 };
    let mut t = if s.horizontal {
        let y = bar.y + bar.height / 2.0;
        if s.tip_reversed {
            place(
                m,
                bar.x - dir * offset,
                y,
                if outside { Anchor::End } else { Anchor::Start },
                Baseline::Middle,
                0.0,
            )
        } else {
            place(
                m,
                bar.x + bar.width + dir * offset,
                y,
                if outside { Anchor::Start } else { Anchor::End },
                Baseline::Middle,
                0.0,
            )
        }
    } else {
        let x = bar.x + bar.width / 2.0;
        if s.tip_reversed {
            place(
                m,
                x,
                bar.y + bar.height + dir * offset,
                Anchor::Middle,
                if outside {
                    Baseline::Hanging
                } else {
                    Baseline::Alphabetic
                },
                0.0,
            )
        } else {
            place(
                m,
                x,
                bar.y - dir * offset,
                Anchor::Middle,
                if outside {
                    Baseline::Alphabetic
                } else {
                    Baseline::Hanging
                },
                0.0,
            )
        }
    };
    t.outside = mark;
    t
}

fn inside_candidates(s: &BarLabelInput<'_>, start: f64, mark: Option<bool>) -> Vec<XyText> {
    let span = if s.horizontal {
        s.bar.width
    } else {
        s.bar.height
    };
    let step = js_max(LABEL_NUDGE_STEP, (span - start) / LABEL_MAX_NUDGE_STEPS);
    let mut out = Vec::new();
    let bar = s.bar.rect();
    let mut off = start;
    while off <= span {
        let c = place_bar_label(s, off, false, mark);
        if fits_within(&c.bx, &bar) {
            out.push(c);
        }
        off += step;
    }
    out
}

fn outside_candidates(s: &BarLabelInput<'_>, start: f64, mark: Option<bool>) -> Vec<XyText> {
    [
        start,
        start + LABEL_NUDGE_STEP,
        start + 2.0 * LABEL_NUDGE_STEP,
    ]
    .into_iter()
    .map(|off| place_bar_label(s, off, true, mark))
    .filter(|c| fits_within(&c.bx, &s.plot))
    .collect()
}

fn covered_by(bx: &Rect, later: Option<&Grid<Rect>>) -> bool {
    later.is_some_and(|g| {
        g.query(bx, 0.0)
            .into_iter()
            .any(|b| boxes_overlap(bx, b, 0.0))
    })
}

struct Search {
    clear: Option<XyText>,
    covered_clear: Option<XyText>,
    best: XyText,
    best_score: usize,
}

fn scan_candidates(
    candidates: Vec<XyText>,
    index: &CollisionIndex,
    later: Option<&Grid<Rect>>,
    best: XyText,
    best_score: usize,
) -> Search {
    let mut covered_clear = None;
    let (mut cur, mut cur_score) = (best, best_score);
    for c in candidates {
        let score = score_box(index, &c.bx, None).primary;
        if score == 0 {
            if !covered_by(&c.bx, later) {
                return Search {
                    clear: Some(c),
                    covered_clear,
                    best: cur,
                    best_score: cur_score,
                };
            }
            if covered_clear.is_none() {
                covered_clear = Some(c);
            }
        } else if score < cur_score {
            cur = c;
            cur_score = score;
        }
    }
    Search {
        clear: None,
        covered_clear,
        best: cur,
        best_score: cur_score,
    }
}

fn outside_fits_plot(bx: &Rect, s: &BarLabelInput<'_>) -> bool {
    let p = &s.plot;
    if s.horizontal {
        if s.tip_reversed {
            bx.x >= p.x
        } else {
            bx.x + bx.width <= p.x + p.width
        }
    } else if s.tip_reversed {
        bx.y + bx.height <= p.y + p.height
    } else {
        bx.y >= p.y
    }
}

fn fallback(s: &BarLabelInput<'_>, outside: bool) -> XyText {
    let def = place_bar_label(s, DATA_LABEL_MARGIN, outside, Some(outside));
    let hits = score_box(s.index, &def.bx, None).primary;
    if hits == 0 {
        return def;
    }
    let alts = if outside {
        outside_candidates(s, DATA_LABEL_MARGIN + LABEL_NUDGE_STEP, Some(true))
    } else {
        inside_candidates(s, DATA_LABEL_MARGIN + LABEL_NUDGE_STEP, Some(false))
    };
    let found = scan_candidates(alts, s.index, s.later_bars, def, hits);
    found.clear.or(found.covered_clear).unwrap_or(found.best)
}

/// `placeBarDataLabel`.
pub(crate) fn place_bar_data_label(s: &BarLabelInput<'_>) -> XyText {
    if s.force_outside {
        return fallback(s, true);
    }
    let def = place_bar_label(s, DATA_LABEL_MARGIN, s.prefer_outside, None);
    if s.prefer_outside && !outside_fits_plot(&def.bx, s) {
        return fallback(s, false);
    }
    let hits = score_box(s.index, &def.bx, None).primary;
    if hits == 0 {
        return def;
    }
    let preferred = if s.prefer_outside {
        outside_candidates(s, DATA_LABEL_MARGIN + LABEL_NUDGE_STEP, None)
    } else {
        inside_candidates(s, DATA_LABEL_MARGIN + LABEL_NUDGE_STEP, None)
    };
    let first = scan_candidates(preferred, s.index, s.later_bars, def, hits);
    if let Some(c) = first.clear {
        return c;
    }
    let opposite = if s.prefer_outside {
        inside_candidates(s, DATA_LABEL_MARGIN, Some(false))
    } else {
        outside_candidates(s, DATA_LABEL_MARGIN, Some(true))
    };
    let second = scan_candidates(
        opposite,
        s.index,
        s.later_bars,
        first.best,
        first.best_score,
    );
    if let Some(c) = second.clear {
        return c;
    }
    first.covered_clear.unwrap_or(second.best)
}

/// `defaultPointLabel`.
pub(crate) fn default_point_label(p: Point, m: &Measured, horizontal: bool) -> XyText {
    if horizontal {
        place(
            m,
            p.x + POINT_LABEL_OFFSET,
            p.y,
            Anchor::Start,
            Baseline::Middle,
            0.0,
        )
    } else {
        place(
            m,
            p.x,
            p.y - POINT_LABEL_OFFSET,
            Anchor::Middle,
            Baseline::Middle,
            0.0,
        )
    }
}

fn point_alternatives(p: Point, m: &Measured, horizontal: bool) -> Vec<XyText> {
    let o = POINT_LABEL_OFFSET;
    let far = o + POINT_LABEL_STEP;
    let farther = o + 2.0 * POINT_LABEL_STEP;
    let mid = |x: f64, y: f64| place(m, x, y, Anchor::Middle, Baseline::Middle, 0.0);
    let start = |x: f64, y: f64| place(m, x, y, Anchor::Start, Baseline::Middle, 0.0);
    let end = |x: f64, y: f64| place(m, x, y, Anchor::End, Baseline::Middle, 0.0);
    if horizontal {
        vec![
            end(p.x - o, p.y),
            mid(p.x, p.y - o),
            mid(p.x, p.y + o),
            start(p.x + far, p.y),
            end(p.x - far, p.y),
            mid(p.x, p.y - far),
            mid(p.x, p.y + far),
        ]
    } else {
        vec![
            mid(p.x, p.y + o),
            mid(p.x, p.y - far),
            mid(p.x, p.y + far),
            start(p.x + o, p.y),
            end(p.x - o, p.y),
            mid(p.x, p.y - farther),
            mid(p.x, p.y + farther),
        ]
    }
}

fn better(a: Score, b: Score) -> bool {
    a.primary < b.primary || (a.primary == b.primary && a.incident < b.incident)
}

/// `resolvePointLabels`.
pub(crate) fn resolve_point_labels(
    pending: &[Pending],
    horizontal: bool,
    plot: Rect,
    canvas: Rect,
    index: &mut CollisionIndex,
) -> Vec<XyText> {
    let mut out = Vec::with_capacity(pending.len());
    for pl in pending {
        let def = default_point_label(pl.point, &pl.measured, horizontal);
        let def_score = score_box(index, &def.bx, Some(pl.point));
        let chosen = if def_score.primary == 0 {
            def
        } else {
            let mut best = def;
            let mut best_score = def_score;
            let mut clear_in_canvas: Option<XyText> = None;
            let mut found = None;
            for c in point_alternatives(pl.point, &pl.measured, horizontal) {
                if !fits_within(&c.bx, &canvas) {
                    continue;
                }
                let score = score_box(index, &c.bx, Some(pl.point));
                if score.primary == 0 && score.incident == 0 {
                    if fits_within(&c.bx, &plot) {
                        found = Some(c);
                        break;
                    }
                    if clear_in_canvas.is_none() {
                        clear_in_canvas = Some(c.clone());
                    }
                }
                if better(score, best_score) {
                    best = c;
                    best_score = score;
                }
            }
            found.or(clear_in_canvas).unwrap_or(best)
        };
        index.add_box(chosen.bx);
        out.push(chosen);
    }
    out
}
