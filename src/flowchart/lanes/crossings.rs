//! `resolveRenderedOrthogonalCrossings` (`direction/materializedGeometry.ts`):
//! the Wybrow-style crossing cleanup of the materialized render geometry.
//! It reroutes one edge, or two together, between the free faces of their
//! nodes along bounded outer channels, keeping only routes that clear the
//! nodes and the other edges and cross fewer of them.

use super::detour::{port, port_path, shared_length, track_path, Side};
use super::geometry::{
    count_bends, dedupe, is_horizontal, is_vertical, orthogonal_segments, simplify, Seg, EPS,
};
use super::siblings::{segment_hits_any_rect, Info};
use super::{pt, Layout, Pt};
use std::collections::{HashMap, HashSet};

const EPS_LOCAL: f64 = 1e-3;
const MIN_SHARED: f64 = 8.0;
const ANCHOR: f64 = 20.0;
const EXTRA_CHANNEL_COUNT: usize = 2;
const MAX_ITERATIONS: usize = 4;
const MAX_PAIR_CANDIDATES_PER_EDGE: usize = 48;
/// `EDGE_ROUTING.ROUTE_TOUCH_TOLERANCE`: the arrowhead gap plus the stroke.
pub(super) const ROUTE_TOUCH_TOLERANCE: f64 = 4.0 + 2.0;

const SIDES: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

/// V8's `Math.hypot` of two numbers: scaled by the larger one, with a
/// compensated sum.
pub(super) fn js_hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    if a.is_infinite() || b.is_infinite() {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    let max = if b > a { b } else { a };
    if max == 0.0 {
        return 0.0;
    }
    let (mut sum, mut compensation) = (0.0f64, 0.0f64);
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

/// `orthogonalSegmentsStrictlyCross`.
pub(super) fn strictly_cross(a1: Pt, b1: Pt, a2: Pt, b2: Pt, e: f64) -> bool {
    let a_h = (a1.y - b1.y).abs() < e;
    let a_v = (a1.x - b1.x).abs() < e;
    let b_h = (a2.y - b2.y).abs() < e;
    let b_v = (a2.x - b2.x).abs() < e;
    if !((a_h && b_v) || (a_v && b_h)) {
        return false;
    }
    let ((ha, hb), (va, vb)) = if a_h {
        ((a1, b1), (a2, b2))
    } else {
        ((a2, b2), (a1, b1))
    };
    let hy = ha.y;
    let (hx0, hx1) = (ha.x.min(hb.x), ha.x.max(hb.x));
    let vx = va.x;
    let (vy0, vy1) = (va.y.min(vb.y), va.y.max(vb.y));
    vx > hx0 + e && vx < hx1 - e && hy > vy0 + e && hy < vy1 - e
}

/// `distanceToSegment(p, s) < tolerance`. The hypotenuse is never shorter
/// than either side, so a far point needs no square root.
fn near_segment(p: Pt, s: &Seg, tolerance: f64) -> bool {
    let dx = (s.a.x.min(s.b.x) - p.x)
        .max(0.0)
        .max(p.x - s.a.x.max(s.b.x));
    let dy = (s.a.y.min(s.b.y) - p.y)
        .max(0.0)
        .max(p.y - s.a.y.max(s.b.y));
    if dx >= tolerance || dy >= tolerance {
        return false;
    }
    js_hypot(dx, dy) < tolerance
}

/// `routesTouchAtBend`.
pub(super) fn routes_touch_at_bend(first: &[Pt], second: &[Pt], tolerance: f64) -> bool {
    Route::new(first).touches_at_bend(&Route::new(second), tolerance)
}

/// A route's deduplicated points, with the segments and bends that
/// `routesTouchAtBend` and the crossing counts read, computed once.
struct Route {
    points: Vec<Pt>,
    segs: Vec<Seg>,
    bends: Vec<Pt>,
    /// The segments' bounding box: left, top, right, bottom.
    bounds: [f64; 4],
}

impl Route {
    fn new(points: &[Pt]) -> Self {
        let points = dedupe(points, EPS);
        let segs = orthogonal_segments(&points, EPS);
        // `bendPoints`: dedupe is idempotent, so these are its segments.
        let bends = (1..segs.len())
            .filter(|&i| segs[i - 1].horizontal != segs[i].horizontal)
            .map(|i| segs[i].a)
            .collect();
        let mut bounds = [f64::INFINITY, f64::INFINITY, -f64::INFINITY, -f64::INFINITY];
        for s in &segs {
            for p in [s.a, s.b] {
                bounds[0] = bounds[0].min(p.x);
                bounds[1] = bounds[1].min(p.y);
                bounds[2] = bounds[2].max(p.x);
                bounds[3] = bounds[3].max(p.y);
            }
        }
        Route {
            points,
            segs,
            bends,
            bounds,
        }
    }

    /// Whether `p` is clearly farther than `tolerance` from every segment:
    /// the margin is doubled, so rounding cannot hide a near point.
    fn far_from(&self, p: Pt, tolerance: f64) -> bool {
        let m = 2.0 * tolerance;
        let [l, t, r, b] = self.bounds;
        p.x < l - m || p.x > r + m || p.y < t - m || p.y > b + m
    }

    /// `routesTouchAtBend(this, other)`.
    fn touches_at_bend(&self, other: &Route, tolerance: f64) -> bool {
        let touches = |bends: &[Pt], route: &Route| {
            bends.iter().any(|&b| {
                !route.far_from(b, tolerance)
                    && route.segs.iter().any(|s| near_segment(b, s, tolerance))
            })
        };
        touches(&self.bends, other) || touches(&other.bends, self)
    }
}

/// `Number.prototype.toFixed(3)`: half-way cases round away from zero.
pub(super) fn to_fixed3(v: f64) -> String {
    if v == 0.0 {
        return "0.000".into();
    }
    let s = format!("{:.3}", v);
    // Only a value whose thousandths end in an exact half can be a tie:
    // skip the exact expansion when it is clearly not one.
    let thousandths = v.abs() * 1000.0;
    if thousandths < 1e9 && (thousandths - thousandths.floor() - 0.5).abs() > 1e-6 {
        return s;
    }
    let exact = format!("{:.80}", v.abs());
    let frac = exact.split('.').nth(1).unwrap_or("");
    let tie = frac.len() > 4 && &frac[3..4] == "5" && frac[4..].bytes().all(|b| b == b'0');
    if !tie {
        return s;
    }
    // Round the magnitude up: the truncation plus a thousandth.
    let int_part = exact.split('.').next().unwrap_or("0");
    let digits = format!("{int_part}{}", &frac[..3]);
    let mut bytes: Vec<u8> = digits.into_bytes();
    let mut i = bytes.len();
    loop {
        if i == 0 {
            bytes.insert(0, b'1');
            break;
        }
        i -= 1;
        if bytes[i] == b'9' {
            bytes[i] = b'0';
        } else {
            bytes[i] += 1;
            break;
        }
    }
    let n = bytes.len();
    let out = format!(
        "{}.{}",
        std::str::from_utf8(&bytes[..n - 3]).unwrap_or("0"),
        std::str::from_utf8(&bytes[n - 3..]).unwrap_or("000")
    );
    if v < 0.0 {
        format!("-{out}")
    } else {
        out
    }
}

/// A coordinate as `toFixed(3)` prints it, as a comparable value.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Fixed3 {
    /// Negative sign and thousandths.
    Num(bool, i128),
    /// Too large for the above: the printed text.
    Text(String),
}

fn fixed3_key(v: f64) -> Fixed3 {
    let thousandths = v.abs() * 1000.0;
    if v != 0.0 && thousandths < 1e9 && (thousandths - thousandths.floor() - 0.5).abs() > 1e-6 {
        // Not a tie, so the nearest integer is what `toFixed(3)` prints.
        return Fixed3::Num(v < 0.0, thousandths.round() as i128);
    }
    let text = to_fixed3(v);
    let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
    match digits.parse() {
        Ok(n) => Fixed3::Num(text.starts_with('-'), n),
        Err(_) => Fixed3::Text(text),
    }
}

/// The `toFixed(3)` path key Mermaid deduplicates candidate paths by.
fn path_key(points: &[Pt]) -> Vec<(Fixed3, Fixed3)> {
    points
        .iter()
        .map(|p| (fixed3_key(p.x), fixed3_key(p.y)))
        .collect()
}

/// `pathLength`: the Manhattan length.
pub(super) fn path_length(points: &[Pt]) -> f64 {
    let mut sum = 0.0;
    for i in 1..points.len() {
        sum += (points[i].x - points[i - 1].x).abs() + (points[i].y - points[i - 1].y).abs();
    }
    sum
}

fn side_is_horizontal(s: Side) -> bool {
    matches!(s, Side::Left | Side::Right)
}

#[derive(Clone, Copy)]
struct Pair {
    first: usize,
    second: usize,
    count: usize,
}

struct Snapshot {
    count: usize,
    pairs: Vec<Pair>,
    edge_set: HashSet<usize>,
    edges: Vec<usize>,
}

struct PairCandidate {
    path: Vec<Pt>,
    segments: Vec<Seg>,
    shared_track_conflicts: Vec<usize>,
    total_bends: usize,
    length: f64,
}

struct PairOption {
    edge: usize,
    candidates: Vec<PairCandidate>,
}

struct Score {
    replacements: Vec<(usize, Vec<Pt>)>,
    crossings: usize,
    bends: usize,
    length: f64,
}

struct Ctx<'a> {
    layout: &'a Layout,
    real_nodes: Vec<Info>,
    node_info: HashMap<String, usize>,
    outside: [f64; 4],
    /// Visible edges, in edge order.
    visible: Vec<usize>,
    edge_index: HashMap<usize, usize>,
    /// The current route of each edge, by edge index.
    routes: Vec<Route>,
}

fn side_slot(s: Side) -> usize {
    match s {
        Side::Top => 0,
        Side::Bottom => 1,
        Side::Left => 2,
        Side::Right => 3,
    }
}

fn crossings_between_segments(a: &[Seg], b: &[Seg]) -> usize {
    let mut count = 0;
    for s in a {
        for t in b {
            if strictly_cross(s.a, s.b, t.a, t.b, EPS_LOCAL) {
                count += 1;
            }
        }
    }
    count
}

fn segs(points: &[Pt]) -> Vec<Seg> {
    orthogonal_segments(points, EPS)
}

impl<'a> Ctx<'a> {
    fn points_of(&self, edge: usize, replacements: &[(usize, Vec<Pt>)]) -> Vec<Pt> {
        match replacements.iter().find(|(e, _)| *e == edge) {
            Some((_, p)) => dedupe(p, EPS),
            None => self.routes[edge].points.clone(),
        }
    }

    /// `segs(points_of(edge, replacements))`, without rebuilding an
    /// unreplaced route.
    fn segs_of(&self, edge: usize, replacements: &[(usize, Vec<Pt>)]) -> Vec<Seg> {
        match replacements.iter().find(|(e, _)| *e == edge) {
            Some((_, p)) => segs(&dedupe(p, EPS)),
            None => self.routes[edge].segs.clone(),
        }
    }

    fn outward_tracks(&self, side: Side) -> [f64; EXTRA_CHANNEL_COUNT + 1] {
        let outward = if matches!(side, Side::Left | Side::Top) {
            -1.0
        } else {
            1.0
        };
        let base = self.outside[side_slot(side)];
        let mut tracks = [0.0; EXTRA_CHANNEL_COUNT + 1];
        for (channel, t) in tracks.iter_mut().enumerate() {
            *t = base + outward * ANCHOR * channel as f64;
        }
        tracks
    }

    fn crossing_snapshot(&self) -> Snapshot {
        let mut count = 0;
        let mut pairs = Vec::new();
        let mut edge_set = HashSet::new();
        let mut order = Vec::new();
        for i in 0..self.visible.len() {
            for j in i + 1..self.visible.len() {
                let n = crossings_between_segments(
                    &self.routes[self.visible[i]].segs,
                    &self.routes[self.visible[j]].segs,
                );
                if n > 0 {
                    count += n;
                    let (first, second) = (self.visible[i], self.visible[j]);
                    pairs.push(Pair {
                        first,
                        second,
                        count: n,
                    });
                    for e in [first, second] {
                        if edge_set.insert(e) {
                            order.push(e);
                        }
                    }
                }
            }
        }
        order.sort_by_key(|e| self.edge_index.get(e).copied().unwrap_or(0));
        Snapshot {
            count,
            pairs,
            edge_set,
            edges: order,
        }
    }

    fn crossings_with_replacements(
        &self,
        current: &Snapshot,
        replacements: &[(usize, Vec<Pt>)],
    ) -> usize {
        if replacements.is_empty() {
            return current.count;
        }
        let changed = |e: usize| replacements.iter().any(|(r, _)| *r == e);
        let mut current_affected = 0;
        for p in &current.pairs {
            if changed(p.first) || changed(p.second) {
                current_affected += p.count;
            }
        }
        let mut replacement_affected = 0;
        for i in 0..self.visible.len() {
            let first = self.visible[i];
            let first_changed = changed(first);
            let mut first_segs: Option<Vec<Seg>> = None;
            for j in i + 1..self.visible.len() {
                let second = self.visible[j];
                let second_changed = changed(second);
                if !first_changed && !second_changed {
                    continue;
                }
                let fs = first_segs.get_or_insert_with(|| self.segs_of(first, replacements));
                replacement_affected += if second_changed {
                    crossings_between_segments(fs, &self.segs_of(second, replacements))
                } else {
                    crossings_between_segments(fs, &self.routes[second].segs)
                };
            }
        }
        current.count - current_affected + replacement_affected
    }

    fn crossing_components(&self, snapshot: &Snapshot) -> Vec<Vec<usize>> {
        let mut neighbors: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut add = |a: usize, b: usize| {
            let list = neighbors.entry(a).or_default();
            if !list.contains(&b) {
                list.push(b);
            }
        };
        for p in &snapshot.pairs {
            add(p.first, p.second);
            add(p.second, p.first);
        }
        let mut components = Vec::new();
        let mut seen = HashSet::new();
        for &edge in &snapshot.edges {
            if seen.contains(&edge) {
                continue;
            }
            let mut queue = vec![edge];
            let mut component = Vec::new();
            seen.insert(edge);
            while let Some(current) = queue.pop() {
                component.push(current);
                for &next in neighbors.get(&current).into_iter().flatten() {
                    if seen.insert(next) {
                        queue.push(next);
                    }
                }
            }
            component.sort_by_key(|e| self.edge_index.get(e).copied().unwrap_or(0));
            if component.len() > 1 {
                components.push(component);
            }
        }
        components
    }

    fn endpoint_ids(&self, edge: usize) -> Vec<&str> {
        let e = &self.layout.edges[edge];
        [e.start.as_str(), e.end.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect()
    }

    fn pair_search_groups(&self, snapshot: &Snapshot) -> Vec<Vec<usize>> {
        let mut groups = Vec::new();
        for component in self.crossing_components(snapshot) {
            let ids: HashSet<&str> = component
                .iter()
                .flat_map(|&e| self.endpoint_ids(e))
                .collect();
            let mut group = component.clone();
            for &edge in &self.visible {
                if component.contains(&edge) {
                    continue;
                }
                if self.endpoint_ids(edge).iter().any(|id| ids.contains(id)) {
                    group.push(edge);
                }
            }
            group.sort_by_key(|e| self.edge_index.get(e).copied().unwrap_or(0));
            groups.push(group);
        }
        groups
    }

    fn path_has_segment_conflict(&self, edge: usize, path: &[Pt]) -> bool {
        let path_segs = segs(path);
        let route = Route::new(path);
        for &other in &self.visible {
            if other == edge {
                continue;
            }
            let other_route = &self.routes[other];
            for c in &path_segs {
                for o in &other_route.segs {
                    if shared_length(c, o, 0.5) >= MIN_SHARED {
                        return true;
                    }
                }
            }
            if route.touches_at_bend(other_route, ROUTE_TOUCH_TOLERANCE) {
                return true;
            }
        }
        false
    }

    fn path_hits_node(&self, edge: usize, path: &[Pt]) -> bool {
        let ids = self.endpoint_ids(edge);
        segs(path)
            .iter()
            .any(|s| segment_hits_any_rect(s.a, s.b, &self.real_nodes, &ids, -2.0))
    }

    fn push_candidate(candidates: &mut Vec<Vec<Pt>>, points: &[Pt]) {
        let candidate = simplify(&dedupe(points, EPS));
        if segs(&candidate).len() + 1 == candidate.len() {
            candidates.push(candidate);
        }
    }

    fn local_track(src: Pt, side: Side, dst: Pt) -> f64 {
        match side {
            Side::Left => src.x.min(dst.x) - ANCHOR,
            Side::Right => src.x.max(dst.x) + ANCHOR,
            Side::Top => src.y.min(dst.y) - ANCHOR,
            Side::Bottom => src.y.max(dst.y) + ANCHOR,
        }
    }

    fn candidates_for_sides(&self, src: Pt, ss: Side, dst: Pt, ds: Side) -> Vec<Vec<Pt>> {
        let mut c: Vec<Vec<Pt>> = Vec::new();
        if let Some(base) = port_path(src, ss, dst, ds, ANCHOR, EPS_LOCAL) {
            Self::push_candidate(&mut c, &base);
        }
        if ss == ds {
            let outward = if matches!(ss, Side::Left | Side::Top) {
                -1.0
            } else {
                1.0
            };
            for seed in [Self::local_track(src, ss, dst), self.outside[side_slot(ss)]] {
                for channel in 0..=EXTRA_CHANNEL_COUNT {
                    Self::push_candidate(
                        &mut c,
                        &track_path(src, ss, dst, seed + outward * ANCHOR * channel as f64),
                    );
                }
            }
        }
        let (sh, dh) = (side_is_horizontal(ss), side_is_horizontal(ds));
        if sh && !dh {
            for x in self.outward_tracks(ss) {
                for y in self.outward_tracks(ds) {
                    Self::push_candidate(&mut c, &[src, pt(x, src.y), pt(x, y), pt(dst.x, y), dst]);
                }
            }
        } else if !sh && dh {
            for y in self.outward_tracks(ss) {
                for x in self.outward_tracks(ds) {
                    Self::push_candidate(&mut c, &[src, pt(src.x, y), pt(x, y), pt(x, dst.y), dst]);
                }
            }
        } else if sh {
            let mut y_tracks = self.outward_tracks(Side::Top).to_vec();
            y_tracks.extend(self.outward_tracks(Side::Bottom));
            for s in self.outward_tracks(ss) {
                for d in self.outward_tracks(ds) {
                    for &y in &y_tracks {
                        Self::push_candidate(
                            &mut c,
                            &[src, pt(s, src.y), pt(s, y), pt(d, y), pt(d, dst.y), dst],
                        );
                    }
                }
            }
        } else {
            let mut x_tracks = self.outward_tracks(Side::Left).to_vec();
            x_tracks.extend(self.outward_tracks(Side::Right));
            for s in self.outward_tracks(ss) {
                for d in self.outward_tracks(ds) {
                    for &x in &x_tracks {
                        Self::push_candidate(
                            &mut c,
                            &[src, pt(src.x, s), pt(x, s), pt(x, d), pt(dst.x, d), dst],
                        );
                    }
                }
            }
        }
        // `dedupeCandidatePaths`.
        let mut seen = HashSet::new();
        c.into_iter()
            .map(|p| dedupe(&p, EPS))
            .filter(|p| {
                let key = path_key(p);
                if seen.contains(&key) || p.len() < 2 {
                    return false;
                }
                seen.insert(key);
                true
            })
            .collect()
    }

    fn terminal_preserving_candidates(&self, edge: usize) -> Vec<Vec<Pt>> {
        let e = &self.layout.edges[edge];
        let dst = (!e.end.is_empty())
            .then(|| self.node_info.get(&e.end))
            .flatten()
            .map(|&k| &self.real_nodes[k]);
        let (Some(dst_node), false) = (dst, e.start.is_empty()) else {
            return Vec::new();
        };
        let points = dedupe(e.points.as_deref().unwrap_or(&[]), EPS);
        if points.len() < 4 {
            return Vec::new();
        }
        let (first, departure) = (points[0], points[1]);
        let mut c = Vec::new();
        let mut ext_x = self.outward_tracks(Side::Left).to_vec();
        ext_x.extend(self.outward_tracks(Side::Right));
        let mut ext_y = self.outward_tracks(Side::Top).to_vec();
        ext_y.extend(self.outward_tracks(Side::Bottom));
        if is_vertical(first, departure, EPS_LOCAL) {
            for side in SIDES {
                let dst = port(dst_node, side);
                let target_y: Vec<f64> = if matches!(side, Side::Top | Side::Bottom) {
                    self.outward_tracks(side).to_vec()
                } else {
                    ext_y.clone()
                };
                for &track in &ext_x {
                    if side_is_horizontal(side) {
                        Self::push_candidate(
                            &mut c,
                            &[
                                first,
                                departure,
                                pt(track, departure.y),
                                pt(track, dst.y),
                                dst,
                            ],
                        );
                    }
                    for &t in &target_y {
                        Self::push_candidate(
                            &mut c,
                            &[
                                first,
                                departure,
                                pt(track, departure.y),
                                pt(track, t),
                                pt(dst.x, t),
                                dst,
                            ],
                        );
                    }
                }
            }
        } else if is_horizontal(first, departure, EPS_LOCAL) {
            for side in SIDES {
                let dst = port(dst_node, side);
                let target_x: Vec<f64> = if matches!(side, Side::Left | Side::Right) {
                    self.outward_tracks(side).to_vec()
                } else {
                    ext_x.clone()
                };
                for &track in &ext_y {
                    if !side_is_horizontal(side) {
                        Self::push_candidate(
                            &mut c,
                            &[
                                first,
                                departure,
                                pt(departure.x, track),
                                pt(dst.x, track),
                                dst,
                            ],
                        );
                    }
                    for &t in &target_x {
                        Self::push_candidate(
                            &mut c,
                            &[
                                first,
                                departure,
                                pt(departure.x, track),
                                pt(t, track),
                                pt(t, dst.y),
                                dst,
                            ],
                        );
                    }
                }
            }
        }
        c
    }

    fn candidate_paths(&self, edge: usize) -> Vec<Vec<Pt>> {
        let e = &self.layout.edges[edge];
        let src = (!e.start.is_empty())
            .then(|| self.node_info.get(&e.start))
            .flatten();
        let dst = (!e.end.is_empty())
            .then(|| self.node_info.get(&e.end))
            .flatten();
        let (Some(&s), Some(&d)) = (src, dst) else {
            return Vec::new();
        };
        let (s, d) = (&self.real_nodes[s], &self.real_nodes[d]);
        let mut c = Vec::new();
        for ss in SIDES {
            let sp = port(s, ss);
            for ds in SIDES {
                c.extend(self.candidates_for_sides(sp, ss, port(d, ds), ds));
            }
        }
        c.extend(self.terminal_preserving_candidates(edge));
        c
    }

    fn shared_track_conflicts(
        &self,
        edge: usize,
        path: &[Pt],
        path_segs: &[Seg],
        base: &HashMap<usize, Vec<Seg>>,
    ) -> Vec<usize> {
        let mut conflicts = Vec::new();
        let route = Route::new(path);
        for &other in &self.visible {
            if other == edge {
                continue;
            }
            let other_segs = &base[&other];
            if path_segs.iter().any(|c| {
                other_segs
                    .iter()
                    .any(|o| shared_length(c, o, 0.5) >= MIN_SHARED)
            }) || route.touches_at_bend(&self.routes[other], ROUTE_TOUCH_TOLERANCE)
            {
                conflicts.push(other);
            }
        }
        conflicts
    }

    fn pair_candidates(
        &self,
        edge: usize,
        current: &Snapshot,
        base: &HashMap<usize, Vec<Seg>>,
        by_edge: &HashMap<usize, usize>,
    ) -> Vec<PairCandidate> {
        let mut seen = HashSet::new();
        struct Scored {
            candidate: Vec<Pt>,
            segments: Vec<Seg>,
            crossings: usize,
            bends: usize,
            total_bends: usize,
            length: f64,
        }
        let mut scored: Vec<Scored> = self
            .candidate_paths(edge)
            .into_iter()
            .map(|c| simplify(&dedupe(&c, EPS)))
            .filter(|c| {
                if self.path_hits_node(edge, c) {
                    return false;
                }
                let key = path_key(c);
                if seen.contains(&key) || c.len() < 2 {
                    return false;
                }
                seen.insert(key);
                true
            })
            .map(|candidate| {
                let segments = segs(&candidate);
                let mut affected = 0;
                for &other in &self.visible {
                    if other == edge {
                        continue;
                    }
                    affected += crossings_between_segments(&segments, &base[&other]);
                }
                let bends = count_bends(&candidate, EPS_LOCAL);
                Scored {
                    crossings: current.count - by_edge.get(&edge).copied().unwrap_or(0) + affected,
                    bends,
                    total_bends: count_bends(&candidate, EPS),
                    length: path_length(&candidate),
                    segments,
                    candidate,
                }
            })
            .filter(|s| s.crossings <= current.count)
            .collect();
        super::js_sort(&mut scored, |a, b| {
            a.crossings
                .cmp(&b.crossings)
                .then(a.bends.cmp(&b.bends))
                .then(super::num_ord(a.length - b.length))
        });
        scored.truncate(MAX_PAIR_CANDIDATES_PER_EDGE);
        scored
            .into_iter()
            .map(|s| PairCandidate {
                shared_track_conflicts: self.shared_track_conflicts(
                    edge,
                    &s.candidate,
                    &s.segments,
                    base,
                ),
                path: s.candidate,
                segments: s.segments,
                total_bends: s.total_bends,
                length: s.length,
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn pair_crossing_count(
        &self,
        current: &Snapshot,
        fe: usize,
        fc: &PairCandidate,
        se: usize,
        sc: &PairCandidate,
        base: &HashMap<usize, Vec<Seg>>,
    ) -> usize {
        let mut current_affected = 0;
        for p in &current.pairs {
            if p.first == fe || p.second == fe || p.first == se || p.second == se {
                current_affected += p.count;
            }
        }
        let mut affected = crossings_between_segments(&fc.segments, &sc.segments);
        for &other in &self.visible {
            if other == fe || other == se {
                continue;
            }
            let o = &base[&other];
            affected += crossings_between_segments(&fc.segments, o)
                + crossings_between_segments(&sc.segments, o);
        }
        current.count - current_affected + affected
    }

    fn best_paired_replacement(&self, current: &Snapshot) -> Option<Vec<(usize, Vec<Pt>)>> {
        let points: HashMap<usize, Vec<Pt>> = self
            .visible
            .iter()
            .map(|&e| (e, self.points_of(e, &[])))
            .collect();
        let current_bends: usize = self
            .visible
            .iter()
            .map(|e| count_bends(&points[e], EPS))
            .sum();
        let mut current_length = 0.0;
        for e in &self.visible {
            current_length += path_length(&points[e]);
        }
        let base: HashMap<usize, Vec<Seg>> = points.iter().map(|(&e, p)| (e, segs(p))).collect();
        let mut by_edge: HashMap<usize, usize> = HashMap::new();
        for p in &current.pairs {
            *by_edge.entry(p.first).or_default() += p.count;
            *by_edge.entry(p.second).or_default() += p.count;
        }
        let base_bends: HashMap<usize, usize> = points
            .iter()
            .map(|(&e, p)| (e, count_bends(p, EPS)))
            .collect();
        let base_length: HashMap<usize, f64> =
            points.iter().map(|(&e, p)| (e, path_length(p))).collect();
        let mut options: HashMap<usize, PairOption> = HashMap::new();
        let groups = self.pair_search_groups(current);
        for group in &groups {
            for &edge in group {
                if options.contains_key(&edge) {
                    continue;
                }
                let candidates = self.pair_candidates(edge, current, &base, &by_edge);
                if !candidates.is_empty() {
                    options.insert(edge, PairOption { edge, candidates });
                }
            }
        }
        let mut best = Score {
            replacements: Vec::new(),
            crossings: current.count,
            bends: current_bends,
            length: current_length,
        };
        let conflicts_only_with =
            |c: &PairCandidate, e: usize| c.shared_track_conflicts.iter().all(|&x| x == e);
        let share_track = |a: &PairCandidate, b: &PairCandidate| {
            a.segments.iter().any(|s| {
                b.segments
                    .iter()
                    .any(|t| shared_length(s, t, 0.5) >= MIN_SHARED)
            }) || routes_touch_at_bend(&a.path, &b.path, ROUTE_TOUCH_TOLERANCE)
        };
        for group in &groups {
            let crossing: HashSet<usize> = group
                .iter()
                .copied()
                .filter(|e| current.edge_set.contains(e))
                .collect();
            let opts: Vec<&PairOption> = group.iter().filter_map(|e| options.get(e)).collect();
            for i in 0..opts.len() {
                let first = opts[i];
                for second in &opts[i + 1..] {
                    if !crossing.contains(&first.edge) && !crossing.contains(&second.edge) {
                        continue;
                    }
                    for fc in &first.candidates {
                        for sc in &second.candidates {
                            if !(conflicts_only_with(fc, second.edge)
                                && conflicts_only_with(sc, first.edge)
                                && !share_track(fc, sc))
                            {
                                continue;
                            }
                            let crossings = self.pair_crossing_count(
                                current,
                                first.edge,
                                fc,
                                second.edge,
                                sc,
                                &base,
                            );
                            if crossings >= current.count {
                                continue;
                            }
                            let bends = current_bends
                                - base_bends.get(&first.edge).copied().unwrap_or(0)
                                - base_bends.get(&second.edge).copied().unwrap_or(0)
                                + fc.total_bends
                                + sc.total_bends;
                            let length = current_length
                                - base_length.get(&first.edge).copied().unwrap_or(0.0)
                                - base_length.get(&second.edge).copied().unwrap_or(0.0)
                                + fc.length
                                + sc.length;
                            let better = crossings < best.crossings
                                || (crossings == best.crossings
                                    && (bends < best.bends
                                        || (bends == best.bends && length < best.length)));
                            if better {
                                best = Score {
                                    replacements: vec![
                                        (first.edge, fc.path.clone()),
                                        (second.edge, sc.path.clone()),
                                    ],
                                    crossings,
                                    bends,
                                    length,
                                };
                            }
                        }
                    }
                }
            }
        }
        (!best.replacements.is_empty()).then_some(best.replacements)
    }
}

/// `resolveRenderedOrthogonalCrossings`.
pub(super) fn resolve_rendered_orthogonal_crossings(layout: &mut Layout) {
    let mut real_nodes = Vec::new();
    for &i in &super::map_order(layout) {
        let n = &layout.nodes[i];
        if n.is_group || n.is_edge_label {
            continue;
        }
        let Some(rect) = super::endpoints::node_rect(n) else {
            continue;
        };
        real_nodes.push(Info {
            id: n.id.clone(),
            cx: n.x.unwrap_or(0.0),
            cy: n.y.unwrap_or(0.0),
            rect,
        });
    }
    if real_nodes.is_empty() {
        return;
    }
    let node_info: HashMap<String, usize> = real_nodes
        .iter()
        .enumerate()
        .map(|(k, n)| (n.id.clone(), k))
        .collect();
    let fold = |f: fn(&Info) -> f64, min: bool| {
        real_nodes.iter().map(f).fold(
            if min {
                f64::INFINITY
            } else {
                f64::NEG_INFINITY
            },
            |a, b| {
                if min {
                    super::sugiyama::js_min(a, b)
                } else {
                    super::sugiyama::js_max(a, b)
                }
            },
        )
    };
    let outside = [
        fold(|n| n.rect.top, true) - ANCHOR,
        fold(|n| n.rect.bottom, false) + ANCHOR,
        fold(|n| n.rect.left, true) - ANCHOR,
        fold(|n| n.rect.right, false) + ANCHOR,
    ];
    let visible: Vec<usize> = (0..layout.edges.len())
        .filter(|&i| !layout.edges[i].is_layout_only)
        .collect();
    let edge_index: HashMap<usize, usize> =
        visible.iter().enumerate().map(|(k, &e)| (e, k)).collect();

    for _ in 0..MAX_ITERATIONS {
        let (best, paired) = {
            let ctx = Ctx {
                layout,
                real_nodes: real_nodes.clone(),
                node_info: node_info.clone(),
                outside,
                visible: visible.clone(),
                edge_index: edge_index.clone(),
                routes: layout
                    .edges
                    .iter()
                    .map(|e| Route::new(e.points.as_deref().unwrap_or(&[])))
                    .collect(),
            };
            let current = ctx.crossing_snapshot();
            let current_crossings = current.count;
            if current_crossings == 0 {
                return;
            }
            let mut best: Option<(usize, Vec<Pt>)> = None;
            let mut best_crossings = current_crossings;
            let mut best_bends = usize::MAX;
            for &edge in &current.edges {
                let current_edge_bends = count_bends(&ctx.points_of(edge, &[]), EPS_LOCAL);
                for candidate in ctx.candidate_paths(edge) {
                    if ctx.path_hits_node(edge, &candidate)
                        || ctx.path_has_segment_conflict(edge, &candidate)
                    {
                        continue;
                    }
                    let replacement = [(edge, candidate)];
                    let candidate_crossings =
                        ctx.crossings_with_replacements(&current, &replacement);
                    let [(_, candidate)] = replacement;
                    let candidate_bends = count_bends(&candidate, EPS_LOCAL);
                    let improves = candidate_crossings < current_crossings
                        || (candidate_crossings == current_crossings
                            && candidate_bends < current_edge_bends);
                    if !improves {
                        continue;
                    }
                    if candidate_crossings > best_crossings
                        || (candidate_crossings == best_crossings && candidate_bends >= best_bends)
                    {
                        continue;
                    }
                    best = Some((edge, candidate));
                    best_crossings = candidate_crossings;
                    best_bends = candidate_bends;
                }
            }
            if best.is_some() {
                (best, None)
            } else {
                (None, ctx.best_paired_replacement(&current))
            }
        };
        if let Some((edge, path)) = best {
            layout.edges[edge].points = Some(path);
            continue;
        }
        let Some(paired) = paired else {
            return;
        };
        for (edge, points) in paired {
            layout.edges[edge].points = Some(points);
        }
    }
}
