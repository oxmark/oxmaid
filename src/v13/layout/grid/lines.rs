//! Ports `packages/layout-grid/src/lines.ts` (Mermaid 13.0.0): the lines the router's routes run
//! on. Each line is a `Track`, open to routes only where it is of use: through each box an edge
//! ends at (its centre line and slots beside it), lanes in the gaps between the boxes of one
//! container and around its content, lanes between boxes that share a row or a column, and a
//! lane on each side of a group's title.

use super::edges::Rect;
use super::scene::{Kind, Scene};
use crate::v13::core::svg::escape::{js_max, js_min};

/// How far a port keeps from the corners of its box (v12's `ROUTE_CLEARANCE_PX`).
pub(crate) const CORNER: f64 = 6.0;
/// The least distance a lane beside a box keeps from the box border (#9035).
const CLEAR: f64 = 22.0;
/// The least length of a route's first and last run before `COST.stub` applies (#9035).
pub(crate) const STUB: f64 = 18.0;
/// Between two lanes of one gap.
const LANE: f64 = 12.0;
/// Lanes around a container's content.
const OUTER: usize = 2;
/// Between two slots of one side (v12's `LANE_SEPARATION_PX`).
pub(crate) const SLOT: f64 = 8.0;
/// Between the ports of unrelated edges on one side (v12's `EDGE_CLEARANCE_PX`).
pub(crate) const APART: f64 = 24.0;
/// Lines closer than this to a line that must be there are left out.
pub(crate) const NEAR: f64 = 2.0;

/// `Track`: a line and where routes may run on it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Track {
    /// The line is `x = at`; else `y = at`.
    pub upright: bool,
    pub at: f64,
    pub lo: f64,
    pub hi: f64,
    /// Routes may run along the stretch itself.
    pub solid: bool,
    /// Routes may run on from both ends of the stretch, up to the first node or title.
    pub rays: bool,
}

type Span = (f64, f64);

fn span(r: &Rect, x: bool) -> Span {
    if x {
        (r.x0, r.x1)
    } else {
        (r.y0, r.y1)
    }
}

const ALL: Span = (f64::NEG_INFINITY, f64::INFINITY);

fn cmp(a: f64, b: f64) -> std::cmp::Ordering {
    a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
}

/// `merged`: `spans` in order, with those that touch or overlap joined.
pub(crate) fn merged(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_by(|a, b| cmp(a.0, b.0).then(cmp(a.1, b.1)));
    let mut out: Vec<Span> = Vec::with_capacity(spans.len());
    for (lo, hi) in spans {
        match out.last_mut() {
            Some(last) if lo <= last.1 => last.1 = js_max(last.1, hi),
            _ => out.push((lo, hi)),
        }
    }
    out
}

/// `lanes`: the lanes of the gap from `lo` to `hi`.
fn lanes(lo: f64, hi: f64, coarse: bool, out: &mut Vec<f64>) {
    let half = (hi - lo) / 2.0;
    if half <= 0.0 {
        return;
    }
    let off = js_min(LANE, half - CLEAR);
    if !coarse && off >= SLOT {
        out.extend([lo + half - off, lo + half, lo + half + off]);
    } else {
        out.push(lo + half);
    }
}

/// `outerLanes`: outer lanes on one side (`dir` -1 below `edge`, 1 above it).
fn outer_lanes(edge: f64, dir: f64, limit: Option<f64>, count: usize, out: &mut Vec<f64>) {
    let bound = match limit {
        None => f64::INFINITY,
        Some(l) => (l - edge) * dir - CORNER,
    };
    for k in 0..count {
        let off = CLEAR + k as f64 * LANE;
        if off <= bound {
            out.push(edge + dir * off);
        } else if k == 0 && bound >= LANE {
            out.push(edge + dir * bound);
        }
    }
}

/// `gapLanes`: lanes along an axis for the boxes of one container.
fn gap_lanes(
    rects: &[Rect],
    x: bool,
    limit: Option<Span>,
    along: Span,
    coarse: bool,
    out: &mut Vec<Track>,
) {
    let m = merged(rects.iter().map(|r| span(r, x)).collect());
    if m.is_empty() {
        return;
    }
    let mut at: Vec<f64> = Vec::new();
    for i in 1..m.len() {
        lanes(m[i - 1].1, m[i].0, coarse, &mut at);
    }
    let count = if coarse { 1 } else { OUTER };
    outer_lanes(m[0].0, -1.0, limit.map(|l| l.0), count, &mut at);
    outer_lanes(m[m.len() - 1].1, 1.0, limit.map(|l| l.1), count, &mut at);
    for v in at {
        out.push(Track {
            upright: x,
            at: v,
            lo: along.0,
            hi: along.1,
            solid: true,
            rays: false,
        });
    }
}

/// `bandLanes`: lanes in the gaps between boxes that share a band on the other axis.
fn band_lanes(rects: &[Rect], x: bool, coarse: bool, out: &mut Vec<Track>) {
    let mut sorted: Vec<Rect> = rects.to_vec();
    sorted.sort_by(|a, b| cmp(span(a, !x).0, span(b, !x).0));
    let mut band: Vec<Span> = Vec::new();
    let mut start = 0.0;
    let mut end = f64::NEG_INFINITY;
    let mut at = Vec::new();
    let mut flush = |band: &mut Vec<Span>, start: f64, end: f64| {
        let m = merged(std::mem::take(band));
        for i in 1..m.len() {
            at.clear();
            lanes(m[i - 1].1, m[i].0, coarse, &mut at);
            for &v in &at {
                out.push(Track {
                    upright: x,
                    at: v,
                    lo: start,
                    hi: end,
                    solid: true,
                    rays: true,
                });
            }
        }
    };
    for r in &sorted {
        let (lo, hi) = span(r, !x);
        if lo > end {
            flush(&mut band, start, end);
            start = lo;
        }
        band.push(span(r, x));
        end = js_max(end, hi);
    }
    flush(&mut band, start, end);
}

/// `Demand`: what the edges that end at a box ask of its lines.
#[derive(Clone, Debug, Default)]
pub(crate) struct Demand {
    /// How many edge ends the box has.
    pub degree: usize,
    /// Offsets from the centre lines that a bundle of parallel edges runs at, first use first.
    pub offsets: Vec<f64>,
    /// Further lines through the box.
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
}

/// `slots`: where the lines through a box with `demand` cross its side from `lo` to `hi`.
fn slots((lo, hi): Span, demand: &Demand, more: &[f64], coarse: bool, out: &mut Vec<f64>) {
    let mid = (lo + hi) / 2.0;
    let room = (hi - lo) / 2.0 - CORNER;
    out.push(mid);
    out.extend_from_slice(more);
    if !coarse && demand.degree > 1 && room >= SLOT {
        let o = if room >= APART { APART } else { SLOT };
        out.extend([mid - o, mid + o]);
        if demand.degree > 3 && room >= 2.0 * o {
            out.extend([mid - 2.0 * o, mid + 2.0 * o]);
        }
    }
    for &o in &demand.offsets {
        if o.abs() <= room {
            out.push(mid + o);
        }
    }
}

/// `ordered`: `must` and `may` in order, without repeats; a `may` line next to another line is
/// dropped.
fn ordered(must: &[f64], may: &[f64]) -> Vec<f64> {
    let mut all: Vec<(f64, bool)> = Vec::with_capacity(must.len() + may.len());
    all.extend(must.iter().map(|&v| (v, true)));
    all.extend(may.iter().map(|&v| (v, false)));
    all.sort_by(|a, b| cmp(a.0, b.0).then(b.1.cmp(&a.1)));
    let mut out: Vec<f64> = Vec::new();
    let mut kept: Vec<bool> = Vec::new();
    for (v, needed) in all {
        if let Some(&last) = out.last() {
            if needed {
                if last == v {
                    continue;
                }
                if !kept[kept.len() - 1] && v - last < NEAR {
                    out.pop();
                    kept.pop();
                }
            } else if v - last < NEAR {
                continue;
            }
        }
        out.push(v);
        kept.push(needed);
    }
    out
}

/// `lineOf`: the index of the line of sorted `a` that stands for `v`: the nearest, a dropped
/// line's neighbour; -1 for none.
pub(crate) fn line_of(a: &[f64], v: f64) -> isize {
    let mut i = 0;
    let mut hi = a.len();
    while i < hi {
        let mid = (i + hi) >> 1;
        if a[mid] < v {
            i = mid + 1;
        } else {
            hi = mid;
        }
    }
    if i < a.len() && a[i] == v {
        return i as isize;
    }
    let before = if i > 0 && v - a[i - 1] < NEAR {
        i as isize - 1
    } else {
        -1
    };
    let after = if i < a.len() && a[i] - v < NEAR {
        i as isize
    } else {
        -1
    };
    if before >= 0 && after >= 0 {
        return if v - a[before as usize] <= a[after as usize] - v {
            before
        } else {
            after
        };
    }
    before.max(after)
}

/// `Lines`.
pub(crate) struct Lines {
    /// The upright lines, in order.
    pub xs: Vec<f64>,
    /// The level lines, in order.
    pub ys: Vec<f64>,
    pub tracks: Vec<Track>,
}

/// `boxTracks`: the tracks through the boxes that edges end at.
fn box_tracks(scene: &Scene<'_>, demands: &[(usize, Demand)], coarse: bool, out: &mut Vec<Track>) {
    let mut at = Vec::new();
    for (i, demand) in demands {
        let b = &scene.boxes[*i];
        // An edge between a group and a box in it runs inside the group.
        let solid = b.kind == Kind::Group;
        at.clear();
        slots(span(&b.r, true), demand, &demand.xs, coarse, &mut at);
        for &v in &at {
            out.push(Track {
                upright: true,
                at: v,
                lo: b.r.y0,
                hi: b.r.y1,
                solid,
                rays: true,
            });
        }
        at.clear();
        slots(span(&b.r, false), demand, &demand.ys, coarse, &mut at);
        for &v in &at {
            out.push(Track {
                upright: false,
                at: v,
                lo: b.r.x0,
                hi: b.r.x1,
                solid,
                rays: true,
            });
        }
    }
}

/// `titleLanes`: a lane on each side of every group's title.
fn title_lanes(scene: &Scene<'_>, out: &mut Vec<Track>) {
    for &group in &scene.titled {
        let Some(title) = scene.titles[group] else {
            continue;
        };
        let g = scene.boxes[group].r;
        let t = scene.boxes[title].r;
        for at in [t.x0 - NEAR, t.x1 + NEAR] {
            if at < g.x0 + CORNER || at > g.x1 - CORNER {
                continue;
            }
            out.push(Track {
                upright: true,
                at,
                lo: g.y0,
                hi: g.y1,
                solid: true,
                rays: true,
            });
        }
    }
}

/// `laneTracks`: the lanes of every container of `scene`.
fn lane_tracks(scene: &Scene<'_>, coarse: bool, out: &mut Vec<Track>) {
    title_lanes(scene, out);
    for (container, items) in &scene.children {
        let rects: Vec<Rect> = items.iter().map(|&i| scene.boxes[i].r).collect();
        let own = (*container >= 0).then(|| scene.boxes[*container as usize].r);
        for x in [true, false] {
            let along = own.map_or(ALL, |o| span(&o, !x));
            gap_lanes(&rects, x, own.map(|o| span(&o, x)), along, coarse, out);
            band_lanes(&rects, x, coarse, out);
        }
    }
}

/// `latticeLines`: the lattice lines of `scene` and where they are open; `demands` by box
/// index, in first-use order. `coarse` lines are fewer.
pub(crate) fn lattice_lines(scene: &Scene<'_>, demands: &[(usize, Demand)], coarse: bool) -> Lines {
    let mut tracks = Vec::new();
    box_tracks(scene, demands, coarse, &mut tracks);
    let fixed = tracks.len();
    lane_tracks(scene, coarse, &mut tracks);
    let (mut must_x, mut must_y, mut may_x, mut may_y) = (vec![], vec![], vec![], vec![]);
    for (k, t) in tracks.iter().enumerate() {
        match (k < fixed, t.upright) {
            (true, true) => must_x.push(t.at),
            (true, false) => must_y.push(t.at),
            (false, true) => may_x.push(t.at),
            (false, false) => may_y.push(t.at),
        }
    }
    Lines {
        xs: ordered(&must_x, &may_x),
        ys: ordered(&must_y, &may_y),
        tracks,
    }
}
