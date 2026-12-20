//! Ports `packages/layout-grid/src/lattice.ts` (Mermaid 13.0.0): the router's lattice, the
//! crossings of the open stretches of the lattice lines and the arcs between neighbouring
//! crossings on one line. A crossing is there only where a level stretch meets an upright one,
//! where a stretch ends at a box, and where it runs over a group's border.
//!
//! An arc knows the innermost group it runs in or along; a level arc has the index of its left
//! crossing, an upright arc that of its upper crossing.

use crate::grid::hash::HashMap;

use super::edges::Rect;
use super::lines::{line_of, merged, Lines, Track};
use super::scene::{Kind, Scene, SceneBox};
use crate::v13::core::svg::escape::{js_max, js_min};

type Span = (f64, f64);

/// `LineIndex`: the lines of one direction and the crossings on each, in order along it.
#[derive(Clone, Debug, Default)]
pub(crate) struct LineIndex {
    pub at: Vec<f64>,
    pub on: Vec<Vec<i32>>,
}

/// `Lattice`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Lattice {
    pub count: usize,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    /// For crossing `v` and direction `d` (0 right, 1 down, 2 left, 3 up), the next crossing,
    /// or -1.
    pub next: Vec<i32>,
    /// For each level arc, 1 + the index of the innermost group it is in, or 0.
    pub box_h: Vec<i32>,
    pub box_v: Vec<i32>,
    /// For each level arc, 1 + the index of an edge whose label it runs through, or 0.
    pub label_h: Vec<i32>,
    pub label_v: Vec<i32>,
    /// How many routes run along each arc (`Uint16Array`).
    pub used_h: Vec<u16>,
    pub used_v: Vec<u16>,
    /// How many routes run level (upright) through each crossing, or turn or end there.
    pub level_at: Vec<u16>,
    pub upright_at: Vec<u16>,
    /// The level lines by y, their crossings by x.
    pub rows: LineIndex,
    /// The upright lines by x, their crossings by y.
    pub columns: LineIndex,
}

/// `lowerBound`: the first index in sorted `a` whose value is at least `v`.
pub(crate) fn lower_bound(a: &[f64], v: f64) -> usize {
    let mut lo = 0;
    let mut hi = a.len();
    while lo < hi {
        let mid = (lo + hi) >> 1;
        if a[mid] < v {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

/// `Wall`: one direction of the scene; `lo`/`hi` run along the lines, `from`/`to` across.
#[derive(Clone, Copy, Debug)]
struct Wall {
    lo: f64,
    hi: f64,
    from: f64,
    to: f64,
    /// 1 + the box's index.
    owner: i32,
}

fn wall(b: &SceneBox, i: usize, upright: bool) -> Wall {
    let r = &b.r;
    if upright {
        Wall {
            lo: r.y0,
            hi: r.y1,
            from: r.x0,
            to: r.x1,
            owner: i as i32 + 1,
        }
    } else {
        Wall {
            lo: r.x0,
            hi: r.x1,
            from: r.y0,
            to: r.y1,
            owner: i as i32 + 1,
        }
    }
}

/// `joined`: in order, touching or overlapping spans joined, empty ones left out.
fn joined(spans: Vec<Span>) -> Vec<Span> {
    let mut m = merged(spans);
    m.retain(|&(lo, hi)| hi > lo);
    m
}

/// `outside`: what is left of the span from `lo` to `hi` outside `solids`, which are in order.
fn outside(lo: f64, hi: f64, solids: &[Wall], out: &mut Vec<Span>) {
    let mut from = lo;
    for s in solids {
        if s.hi <= from || s.hi <= s.lo {
            continue;
        }
        if s.lo >= hi {
            break;
        }
        if s.lo > from {
            out.push((from, s.lo));
        }
        from = s.hi;
    }
    if hi > from {
        out.push((from, hi));
    }
}

/// `rays`: a track's two rays, from each end of its stretch to the first of `solids`, or to
/// `extent`.
fn rays(t: &Track, solids: &[Wall], extent: Span, out: &mut Vec<Span>) {
    let mut up = extent.1;
    let mut down = extent.0;
    for s in solids {
        if s.hi <= s.lo {
            continue;
        }
        if s.hi > t.hi {
            up = js_min(up, js_max(t.hi, s.lo));
        }
        if s.lo < t.lo {
            down = js_max(down, js_min(t.lo, s.hi));
        }
    }
    out.push((t.hi, up));
    out.push((down, t.lo));
}

/// `Line`: where it is, where it is open, and the groups it runs in or along, outermost first.
struct Line {
    at: f64,
    spans: Vec<Span>,
    groups: Vec<Wall>,
}

/// The lines of sorted `at` that each of `walls` spans across (`from <= v <= to`), each line's
/// list in the walls' order.
fn stabbed(at: &[f64], walls: &[Wall]) -> Vec<Vec<Wall>> {
    let mut out: Vec<Vec<Wall>> = vec![Vec::new(); at.len()];
    for w in walls {
        let mut k = lower_bound(at, w.from);
        while k < at.len() && at[k] <= w.to {
            out[k].push(*w);
            k += 1;
        }
    }
    out
}

/// `openLines`: the open lines of one direction, in order.
fn open_lines(scene: &Scene<'_>, lines: &Lines, upright: bool, extent: Span) -> Vec<Line> {
    let at: &[f64] = if upright { &lines.xs } else { &lines.ys };
    let mut tracks: Vec<Vec<&Track>> = vec![Vec::new(); at.len()];
    for t in &lines.tracks {
        if t.upright != upright {
            continue;
        }
        let k = line_of(at, t.at);
        if k >= 0 {
            tracks[k as usize].push(t);
        }
    }
    let mut solids: Vec<Wall> = Vec::new();
    let mut groups: Vec<Wall> = Vec::new();
    for (i, b) in scene.boxes.iter().enumerate() {
        if b.kind == Kind::Group {
            groups.push(wall(b, i, upright));
        } else {
            solids.push(wall(b, i, upright));
        }
    }
    solids.sort_by(|a, b| a.lo.partial_cmp(&b.lo).unwrap_or(std::cmp::Ordering::Equal));
    let blocked = stabbed(at, &solids);
    let mut inside = stabbed(at, &groups);
    let mut spans: Vec<Span> = Vec::new();
    tracks
        .iter()
        .enumerate()
        .map(|(k, list)| {
            let blocked = &blocked[k];
            spans.clear();
            for t in list {
                if t.solid {
                    outside(
                        js_max(t.lo, extent.0),
                        js_min(t.hi, extent.1),
                        blocked,
                        &mut spans,
                    );
                }
                if t.rays {
                    rays(t, blocked, extent, &mut spans);
                }
            }
            Line {
                at: at[k],
                spans: joined(spans.clone()),
                groups: std::mem::take(&mut inside[k]),
            }
        })
        .collect()
}

/// `spanAt`: the index of the span of `spans` that holds `v`, or -1.
fn span_at(spans: &[Span], v: f64) -> isize {
    let mut lo: isize = 0;
    let mut hi: isize = spans.len() as isize - 1;
    while lo <= hi {
        let mid = (lo + hi) >> 1;
        let s = spans[mid as usize];
        if v < s.0 {
            hi = mid - 1;
        } else if v > s.1 {
            lo = mid + 1;
        } else {
            return mid;
        }
    }
    -1
}

/// A number as a `Map` key (`SameValueZero`).
fn key(v: f64) -> u64 {
    if v == 0.0 {
        0
    } else if v.is_nan() {
        f64::NAN.to_bits()
    } else {
        v.to_bits()
    }
}

/// `Crossings`: the crossings while the lattice is built.
struct Crossings {
    x: Vec<f64>,
    y: Vec<f64>,
    ids: HashMap<(u64, u64), i32>,
    /// The crossings on each row and on each column, in no order, perhaps repeated.
    rows: Vec<Vec<i32>>,
    columns: Vec<Vec<i32>>,
}

impl Crossings {
    /// `crossing`: the crossing at `(x, y)`, made if it is not there.
    fn crossing(&mut self, x: f64, y: f64) -> i32 {
        let n = self.x.len() as i32;
        let id = *self.ids.entry((key(y), key(x))).or_insert(n);
        if id == n {
            self.x.push(x);
            self.y.push(y);
        }
        id
    }
}

/// `ownCrossings`: the ends of a line's spans, and where it runs over a group's border.
fn own_crossings(c: &mut Crossings, line: &Line, upright: bool, k: usize, rows: bool) {
    let add = |c: &mut Crossings, v: f64| {
        let id = if upright {
            c.crossing(line.at, v)
        } else {
            c.crossing(v, line.at)
        };
        if rows {
            c.rows[k].push(id);
        } else {
            c.columns[k].push(id);
        }
    };
    for &(lo, hi) in &line.spans {
        add(c, lo);
        add(c, hi);
        for g in &line.groups {
            if g.lo > lo && g.lo < hi {
                add(c, g.lo);
            }
            if g.hi > lo && g.hi < hi {
                add(c, g.hi);
            }
        }
    }
}

/// `meet`: the crossings of every column with every row, while there are no more than `most`.
fn meet(c: &mut Crossings, rows: &[Line], columns: &[Line], most: usize) {
    let ys: Vec<f64> = rows.iter().map(|r| r.at).collect();
    for (i, column) in columns.iter().enumerate() {
        if c.x.len() > most {
            continue;
        }
        for &(lo, hi) in &column.spans {
            let mut j = lower_bound(&ys, lo);
            while j < rows.len() && ys[j] <= hi {
                if span_at(&rows[j].spans, column.at) >= 0 {
                    let id = c.crossing(column.at, ys[j]);
                    c.rows[j].push(id);
                    c.columns[i].push(id);
                }
                j += 1;
            }
        }
    }
}

/// `ownerAt`: 1 + the index of the innermost group of `line` around the point `v`, or 0.
fn owner_at(line: &Line, v: f64) -> i32 {
    let mut owner = 0;
    for g in &line.groups {
        if g.lo <= v && v <= g.hi {
            owner = g.owner;
        }
    }
    owner
}

/// `link`: joins the crossings of each line of one direction into arcs; `forward` is 0 for
/// rows, 1 for columns.
fn link(l: &mut Lattice, lines: &[Line], lists: Vec<Vec<i32>>, forward: usize) -> LineIndex {
    let mut seen = vec![false; l.count];
    let mut on = Vec::with_capacity(lists.len());
    for (k, list) in lists.into_iter().enumerate() {
        let line = &lines[k];
        let mut ids: Vec<i32> = Vec::with_capacity(list.len());
        for id in list {
            if !seen[id as usize] {
                seen[id as usize] = true;
                ids.push(id);
            }
        }
        for &id in &ids {
            seen[id as usize] = false;
        }
        {
            let along = if forward == 0 { &l.x } else { &l.y };
            ids.sort_by(|&a, &b| {
                along[a as usize]
                    .partial_cmp(&along[b as usize])
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        for i in 0..ids.len().saturating_sub(1) {
            let (a, b) = (ids[i] as usize, ids[i + 1] as usize);
            let along = if forward == 0 { &l.x } else { &l.y };
            let (va, vb) = (along[a], along[b]);
            let s = span_at(&line.spans, va);
            // An arc joins two crossings of one span.
            if s < 0 || line.spans[s as usize].1 < vb {
                continue;
            }
            l.next[a * 4 + forward] = b as i32;
            l.next[b * 4 + forward + 2] = a as i32;
            let owner = owner_at(line, (va + vb) / 2.0);
            if forward == 0 {
                l.box_h[a] = owner;
            } else {
                l.box_v[a] = owner;
            }
        }
        on.push(ids);
    }
    LineIndex {
        at: lines.iter().map(|line| line.at).collect(),
        on,
    }
}

/// `extents`: the stretch of each axis that holds every box and every line.
fn extents(scene: &Scene<'_>, lines: &Lines) -> (Span, Span) {
    let first = |a: &[f64]| a.first().copied().unwrap_or(0.0);
    let last = |a: &[f64]| a.last().copied().unwrap_or(0.0);
    let mut x = (first(&lines.xs), last(&lines.xs));
    let mut y = (first(&lines.ys), last(&lines.ys));
    for b in &scene.boxes {
        x.0 = js_min(x.0, b.r.x0);
        x.1 = js_max(x.1, b.r.x1);
        y.0 = js_min(y.0, b.r.y0);
        y.1 = js_max(y.1, b.r.y1);
    }
    (x, y)
}

/// `buildLattice`: the lattice of `scene` on `lines`, or `None` when it would have more than
/// `most` crossings.
pub(crate) fn build_lattice(scene: &Scene<'_>, lines: &Lines, most: usize) -> Option<Lattice> {
    let (ex, ey) = extents(scene, lines);
    let columns = open_lines(scene, lines, true, ey);
    let rows = open_lines(scene, lines, false, ex);
    let mut c = Crossings {
        x: Vec::new(),
        y: Vec::new(),
        ids: HashMap::default(),
        rows: vec![Vec::new(); rows.len()],
        columns: vec![Vec::new(); columns.len()],
    };
    for (k, line) in rows.iter().enumerate() {
        own_crossings(&mut c, line, false, k, true);
    }
    for (k, line) in columns.iter().enumerate() {
        own_crossings(&mut c, line, true, k, false);
    }
    meet(&mut c, &rows, &columns, most);
    let count = c.x.len();
    if count > most {
        return None;
    }
    let mut l = Lattice {
        count,
        next: vec![-1; count * 4],
        box_h: vec![0; count],
        box_v: vec![0; count],
        label_h: vec![0; count],
        label_v: vec![0; count],
        used_h: vec![0; count],
        used_v: vec![0; count],
        level_at: vec![0; count],
        upright_at: vec![0; count],
        x: c.x,
        y: c.y,
        rows: LineIndex::default(),
        columns: LineIndex::default(),
    };
    l.rows = link(&mut l, &rows, c.rows, 0);
    l.columns = link(&mut l, &columns, c.columns, 1);
    Some(l)
}

/// `isLevel`: whether the arc between the neighbouring crossings `a` and `b` is level.
pub(crate) fn is_level(l: &Lattice, a: usize, b: usize) -> bool {
    l.y[a] == l.y[b]
}

/// `arcOf`: the index of the arc between neighbouring crossings: its left or upper end.
pub(crate) fn arc_of(l: &Lattice, a: usize, b: usize) -> usize {
    if l.x[a] < l.x[b] || l.y[a] < l.y[b] {
        a
    } else {
        b
    }
}

/// `paintLines`: writes `value` as the label of the arcs of one direction that run through a
/// box.
fn paint_lines(l: &mut Lattice, forward: usize, across: Span, along_span: Span, value: i32) {
    let index = if forward == 0 { &l.rows } else { &l.columns };
    let along = if forward == 0 { &l.x } else { &l.y };
    let label = if forward == 0 {
        &mut l.label_h
    } else {
        &mut l.label_v
    };
    let mut k = lower_bound(&index.at, across.0);
    while k < index.at.len() {
        if index.at[k] > across.1 {
            break;
        }
        for &v in &index.on[k] {
            let to = l.next[v as usize * 4 + forward];
            if to >= 0 && along[v as usize] < along_span.1 && along[to as usize] > along_span.0 {
                label[v as usize] = value;
            }
        }
        k += 1;
    }
}

/// `paintLabel`: writes `value` as the label of the arcs that run through `r` or along its
/// sides.
pub(crate) fn paint_label(l: &mut Lattice, r: &Rect, value: i32) {
    paint_lines(l, 0, (r.y0, r.y1), (r.x0, r.x1), value);
    paint_lines(l, 1, (r.x0, r.x1), (r.y0, r.y1), value);
}

/// `crossingOn`: the crossing of line `k` of the rows (`forward` 0) or columns (1) at `v`
/// along it, or -1.
pub(crate) fn crossing_on(l: &Lattice, forward: usize, k: usize, v: f64) -> i32 {
    let (index, along) = if forward == 0 {
        (&l.rows, &l.x)
    } else {
        (&l.columns, &l.y)
    };
    let ids = &index.on[k];
    let mut lo = 0;
    let mut hi = ids.len();
    while lo < hi {
        let mid = (lo + hi) >> 1;
        if along[ids[mid] as usize] < v {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo < ids.len() && along[ids[lo] as usize] == v {
        ids[lo]
    } else {
        -1
    }
}

/// `mark`: adds `by` (1 or -1) to the use counts of the route through the crossings `path`.
pub(crate) fn mark(l: &mut Lattice, path: &[i32], by: i32) {
    let add = |c: &mut u16| *c = (i32::from(*c) + by) as u16;
    for w in path.windows(2) {
        let (a, b) = (w[0] as usize, w[1] as usize);
        let arc = arc_of(l, a, b);
        if is_level(l, a, b) {
            add(&mut l.used_h[arc]);
            add(&mut l.level_at[a]);
            add(&mut l.level_at[b]);
        } else {
            add(&mut l.used_v[arc]);
            add(&mut l.upright_at[a]);
            add(&mut l.upright_at[b]);
        }
    }
}
