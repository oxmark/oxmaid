//! `routerTopology.ts`: per-container orthogonal visibility graphs and the
//! small per-search endpoint overlays on top of them.

use super::geom::*;
use super::types::{GridSide, Point, RouterRect};
use super::{LimitReason, RouteErr};
use crate::grid::hash::HashMap;

pub(crate) const ROUTE_CLEARANCE_PX: f64 = 6.0;
pub(crate) const EDGE_CLEARANCE_PX: f64 = 24.0;
const DEFAULT_MAX_VERTICES: usize = 50_000;
const MAX_VISIBILITY_ADJACENCY_PER_VERTEX: usize = 4;
pub(crate) const DEFAULT_MAX_ROUTING_ESTIMATED_BYTES: f64 = 64.0 * 1024.0 * 1024.0;

/// `PortalRange`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PortalRange {
    pub side: GridSide,
    pub low: f64,
    pub high: f64,
    pub coordinate: Option<f64>,
}

/// `PairedPortal` (the parts routing reads).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PairedPortal {
    pub owner: usize,
    pub side: GridSide,
    pub tangential_coordinate: f64,
    pub interior: Point,
    pub exterior: Point,
}

/// One closed interval list of an [`IntervalIndex`]: a range of `data`.
#[derive(Clone, Copy)]
struct Span {
    start: u32,
    end: u32,
}

struct Band {
    low: f64,
    high: f64,
    intervals: Span,
}

/// `CompressedIntervalIndex`.
pub(crate) struct IntervalIndex {
    bands: Vec<Band>,
    /// Every boundary coordinate, sorted, with its strict interval list.
    strict: Vec<(f64, Span)>,
    data: Vec<(f64, f64)>,
    pub interval_count: usize,
}

impl IntervalIndex {
    #[inline]
    fn slice(&self, span: Span) -> &[(f64, f64)] {
        &self.data[span.start as usize..span.end as usize]
    }

    fn containing_band(&self, coordinate: f64) -> Option<&Band> {
        let mut low: isize = 0;
        let mut high: isize = self.bands.len() as isize - 1;
        while low <= high {
            let middle = ((low + high) as usize) >> 1;
            let band = &self.bands[middle];
            if coordinate <= band.low {
                high = middle as isize - 1;
            } else if coordinate >= band.high {
                low = middle as isize + 1;
            } else {
                return Some(band);
            }
        }
        None
    }

    fn by_low(&self, coordinate: f64) -> Option<&Band> {
        let i = self.bands.partition_point(|b| b.low < coordinate);
        self.bands.get(i).filter(|b| b.low == coordinate)
    }

    fn by_high(&self, coordinate: f64) -> Option<&Band> {
        let i = self.bands.partition_point(|b| b.high < coordinate);
        self.bands.get(i).filter(|b| b.high == coordinate)
    }

    fn strict_get(&self, coordinate: f64) -> Option<Span> {
        let i = self.strict.partition_point(|s| s.0 < coordinate);
        self.strict
            .get(i)
            .filter(|s| s.0 == coordinate)
            .map(|s| s.1)
    }

    fn lookup(&self, coordinate: f64) -> Option<&[(f64, f64)]> {
        if let Some(span) = self.strict_get(coordinate) {
            return Some(self.slice(span));
        }
        self.containing_band(coordinate)
            .map(|b| self.slice(b.intervals))
    }

    fn overlaps(intervals: &[(f64, f64)], low: f64, high: f64) -> bool {
        let left = intervals.partition_point(|iv| iv.1 <= low);
        left < intervals.len() && intervals[left].0 < high
    }

    pub(crate) fn intersects(&self, coordinate: f64, start: f64, end: f64) -> bool {
        let low = js_min(start, end);
        let high = js_max(start, end);
        let before = self.by_high(coordinate);
        let after = self.by_low(coordinate);
        if before.is_none() && after.is_none() {
            return match self.containing_band(coordinate) {
                Some(band) => Self::overlaps(self.slice(band.intervals), low, high),
                None => false,
            };
        }
        let (Some(before), Some(after)) = (before, after) else {
            return false;
        };
        let b = self.slice(before.intervals);
        let a = self.slice(after.intervals);
        let mut bi = 0;
        let mut ai = 0;
        while bi < b.len() && ai < a.len() {
            let overlap_low = js_max(js_max(low, b[bi].0), a[ai].0);
            let overlap_high = js_min(js_min(high, b[bi].1), a[ai].1);
            if overlap_low < overlap_high {
                return true;
            }
            if b[bi].1 < a[ai].1 {
                bi += 1;
            } else {
                ai += 1;
            }
        }
        false
    }

    pub(crate) fn contains(&self, coordinate: f64, varying: f64) -> bool {
        let Some(intervals) = self.lookup(coordinate) else {
            return false;
        };
        let low = intervals.partition_point(|iv| iv.0 < varying);
        low > 0 && varying < intervals[low - 1].1
    }

    pub(crate) fn nearest_boundary(
        &self,
        coordinate: f64,
        origin: f64,
        negative: bool,
    ) -> Option<f64> {
        let intervals = self.lookup(coordinate)?;
        if negative {
            let low = intervals.partition_point(|iv| iv.1 <= origin);
            return (low > 0).then(|| intervals[low - 1].1);
        }
        let low = intervals.partition_point(|iv| iv.0 < origin);
        intervals.get(low).map(|iv| iv.0)
    }
}

/// A search arc: `RouterSearchArc` (portal arcs never occur here, so the
/// boundary transition count is always 0).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Arc {
    pub to: u32,
    /// Orientation ordinal: 1 for H, 2 for V.
    pub ori: u8,
    pub len: f64,
}

/// `ContainerRoutingTopology`.
pub(crate) struct Topology {
    pub bounds: RouterRect,
    pub points: Vec<Point>,
    arc_start: Vec<u32>,
    arcs: Vec<Arc>,
    point_ids: HashMap<(u64, u64), u32>,
    h_lines: HashMap<u64, Vec<u32>>,
    v_lines: HashMap<u64, Vec<u32>>,
    pub adjacency_entries: usize,
    pub h_intervals: IntervalIndex,
    pub v_intervals: IntervalIndex,
    pub estimated_bytes: f64,
}

impl Topology {
    #[inline]
    pub(crate) fn arcs(&self, id: u32) -> &[Arc] {
        &self.arcs[self.arc_start[id as usize] as usize..self.arc_start[id as usize + 1] as usize]
    }

    /// The number of arcs of the base graph.
    pub(crate) fn arc_count(&self) -> usize {
        self.arcs.len()
    }
}

/// The inputs of `buildContainerRoutingTopology`.
pub(crate) struct ContainerTopologyInput<'a> {
    pub bounds: RouterRect,
    pub obstacles: &'a [RouterRect],
    pub portal_ranges: &'a [PortalRange],
}

fn normalize_coordinate(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

/// `normalizeRect`.
pub(crate) fn normalize_rect(rect: RouterRect) -> Result<RouterRect, RouteErr> {
    if ![rect.left, rect.right, rect.top, rect.bottom]
        .iter()
        .all(|v| v.is_finite())
    {
        return Err(RouteErr::other(
            "Grid routing geometry must contain only finite coordinates",
        ));
    }
    let left = normalize_coordinate(js_min(rect.left, rect.right));
    let right = normalize_coordinate(js_max(rect.left, rect.right));
    let top = normalize_coordinate(js_min(rect.top, rect.bottom));
    let bottom = normalize_coordinate(js_max(rect.top, rect.bottom));
    if left == right || top == bottom {
        return Err(RouteErr::other(
            "Grid routing rectangles must have positive area",
        ));
    }
    Ok(RouterRect {
        left,
        right,
        top,
        bottom,
    })
}

fn inflate_and_clip(
    input: RouterRect,
    domain: &RouterRect,
) -> Result<Option<RouterRect>, RouteErr> {
    let b = normalize_rect(input)?;
    let o = RouterRect {
        left: js_max(domain.left, b.left - ROUTE_CLEARANCE_PX),
        right: js_min(domain.right, b.right + ROUTE_CLEARANCE_PX),
        top: js_max(domain.top, b.top - ROUTE_CLEARANCE_PX),
        bottom: js_min(domain.bottom, b.bottom + ROUTE_CLEARANCE_PX),
    };
    Ok((o.left < o.right && o.top < o.bottom).then_some(o))
}

/// `mergeObstacleIntervals` without ids.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
fn merge_intervals(intervals: &mut [(f64, f64)], out: &mut Vec<(f64, f64)>) {
    out.clear();
    intervals.sort_by(|a, b| ord(or(a.0 - b.0, || a.1 - b.1)));
    for &iv in intervals.iter() {
        match out.last_mut() {
            Some(prev) if !(iv.0 > prev.1) => prev.1 = js_max(prev.1, iv.1),
            _ => out.push(iv),
        }
    }
}

/// `unionObstacles`.
fn union_obstacles(obstacles: &[RouterRect]) -> Vec<RouterRect> {
    let mut xs: Vec<f64> = Vec::with_capacity(obstacles.len() * 2);
    let mut seen: HashMap<u64, ()> = HashMap::default();
    for o in obstacles {
        for x in [o.left, o.right] {
            if seen.insert(num_key(x), ()).is_none() {
                xs.push(x);
            }
        }
    }
    sort_numbers(&mut xs);
    let mut active: Vec<usize> = Vec::new();
    let mut slabs: Vec<RouterRect> = Vec::new();
    let mut previous: HashMap<(u64, u64), usize> = HashMap::default();
    let mut next: HashMap<(u64, u64), usize> = HashMap::default();
    let mut ivs = Vec::new();
    let mut merged = Vec::new();
    for index in 0..xs.len().saturating_sub(1) {
        let left = xs[index];
        let right = xs[index + 1];
        active.retain(|&i| obstacles[i].right != left);
        for (i, o) in obstacles.iter().enumerate() {
            if o.left == left {
                active.push(i);
            }
        }
        next.clear();
        ivs.clear();
        ivs.extend(
            active
                .iter()
                .map(|&i| (obstacles[i].top, obstacles[i].bottom)),
        );
        merge_intervals(&mut ivs, &mut merged);
        for &(low, high) in &merged {
            let key = (num_key(low), num_key(high));
            if let Some(&slab) = previous.get(&key) {
                slabs[slab].right = right;
                next.insert(key, slab);
            } else {
                slabs.push(RouterRect {
                    left,
                    right,
                    top: low,
                    bottom: high,
                });
                next.insert(key, slabs.len() - 1);
            }
        }
        std::mem::swap(&mut previous, &mut next);
    }
    slabs.sort_by(|a, b| {
        ord(or(a.top - b.top, || {
            or(a.left - b.left, || {
                or(a.bottom - b.bottom, || a.right - b.right)
            })
        }))
    });
    slabs
}

/// A `VertexRecord`: kind is the `compareCodeUnits` rank of
/// corner, endpoint, lane, portal, projection; side is
/// `topologySideOrdinal`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rec {
    pub p: Point,
    pub kind: u8,
    pub side: u8,
}

pub(crate) const K_CORNER: u8 = 0;
pub(crate) const K_ENDPOINT: u8 = 1;
pub(crate) const K_LANE: u8 = 2;
pub(crate) const K_PORTAL: u8 = 3;
pub(crate) const K_PROJECTION: u8 = 4;
const NO_SIDE: u8 = 4;

fn side_ordinal(side: GridSide) -> u8 {
    match side {
        GridSide::Left => 0,
        GridSide::Right => 1,
        GridSide::Top => 2,
        GridSide::Bottom => 3,
    }
}

#[inline]
fn rec_order(a: &Rec, b: &Rec) -> std::cmp::Ordering {
    a.kind
        .cmp(&b.kind)
        .then(a.side.cmp(&b.side))
        .then_with(|| ord(or(a.p.x - b.p.x, || a.p.y - b.p.y)))
}

/// `canonicalRecords`: sorted, normalized, first record per point.
fn canonical_records(records: &mut [Rec]) -> Vec<Rec> {
    records.sort_by(rec_order);
    let mut seen: HashMap<(u64, u64), ()> =
        HashMap::with_capacity_and_hasher(records.len(), Default::default());
    let mut out = Vec::with_capacity(records.len());
    for r in records.iter() {
        let p = Point::new(normalize_coordinate(r.p.x), normalize_coordinate(r.p.y));
        if seen.insert(point_key(p), ()).is_none() {
            out.push(Rec { p, ..*r });
        }
    }
    out
}

fn corner_records(b: &RouterRect, out: &mut Vec<Rec>) {
    for p in [
        Point::new(b.left, b.top),
        Point::new(b.right, b.top),
        Point::new(b.left, b.bottom),
        Point::new(b.right, b.bottom),
    ] {
        out.push(Rec {
            p,
            kind: K_CORNER,
            side: NO_SIDE,
        });
    }
}

fn portal_records(range: &PortalRange, bounds: &RouterRect, out: &mut Vec<Rec>) {
    let coordinate = range.coordinate.unwrap_or(match range.side {
        GridSide::Left => bounds.left,
        GridSide::Right => bounds.right,
        GridSide::Top => bounds.top,
        GridSide::Bottom => bounds.bottom,
    });
    let points = if range.side.is_vertical() {
        [
            Point::new(coordinate, range.low),
            Point::new(coordinate, range.high),
        ]
    } else {
        [
            Point::new(range.low, coordinate),
            Point::new(range.high, coordinate),
        ]
    };
    for p in points {
        out.push(Rec {
            p,
            kind: K_PORTAL,
            side: side_ordinal(range.side),
        });
    }
}

/// `rayHit`.
fn ray_hit(p: Point, side: u8, bounds: &RouterRect, h: &IntervalIndex, v: &IntervalIndex) -> Point {
    match side {
        0 => Point::new(
            h.nearest_boundary(p.y, p.x, true).unwrap_or(bounds.left),
            p.y,
        ),
        1 => Point::new(
            h.nearest_boundary(p.y, p.x, false).unwrap_or(bounds.right),
            p.y,
        ),
        2 => Point::new(
            p.x,
            v.nearest_boundary(p.x, p.y, true).unwrap_or(bounds.top),
        ),
        _ => Point::new(
            p.x,
            v.nearest_boundary(p.x, p.y, false).unwrap_or(bounds.bottom),
        ),
    }
}

fn estimated_topology_bytes(
    vertices: usize,
    adjacency: usize,
    obstacles: usize,
    intervals: usize,
) -> f64 {
    vertices as f64 * 64.0
        + adjacency as f64 * 56.0
        + obstacles as f64 * 48.0
        + intervals as f64 * 24.0
}

fn enforce_cap(actual: f64, maximum: f64, reason: LimitReason) -> Result<(), RouteErr> {
    if actual > maximum {
        Err(RouteErr::Limit {
            reason,
            invocation: false,
        })
    } else {
        Ok(())
    }
}

/// `createIntervalIndex`: `horizontal` sweeps tops/bottoms and indexes
/// x-intervals.
fn create_interval_index(
    obstacles: &[RouterRect],
    horizontal: bool,
    budget: &mut usize,
    max_bytes: f64,
) -> Result<IntervalIndex, RouteErr> {
    type Edge = fn(&RouterRect) -> f64;
    let (start_of, end_of, low_of, high_of): (Edge, Edge, Edge, Edge) = if horizontal {
        (|o| o.top, |o| o.bottom, |o| o.left, |o| o.right)
    } else {
        (|o| o.left, |o| o.right, |o| o.top, |o| o.bottom)
    };
    let mut coordinates: Vec<f64> = Vec::new();
    let mut seen: HashMap<u64, ()> = HashMap::default();
    for o in obstacles {
        for c in [start_of(o), end_of(o)] {
            if seen.insert(num_key(c), ()).is_none() {
                coordinates.push(c);
            }
        }
    }
    sort_numbers(&mut coordinates);
    let mut index = IntervalIndex {
        bands: Vec::new(),
        strict: Vec::with_capacity(coordinates.len()),
        data: Vec::new(),
        interval_count: 0,
    };
    let mut active: Vec<usize> = Vec::new();
    let mut ivs = Vec::new();
    let mut merged = Vec::new();
    let freeze = |index: &mut IntervalIndex, merged: &[(f64, f64)], budget: &mut usize| {
        let count = *budget + merged.len();
        enforce_cap(
            estimated_topology_bytes(0, 0, obstacles.len(), count),
            max_bytes,
            LimitReason::EstimatedMemory,
        )?;
        *budget = count;
        index.interval_count += merged.len();
        let start = index.data.len() as u32;
        index.data.extend_from_slice(merged);
        Ok::<Span, RouteErr>(Span {
            start,
            end: index.data.len() as u32,
        })
    };
    for i in 0..coordinates.len() {
        let coordinate = coordinates[i];
        active.retain(|&o| end_of(&obstacles[o]) != coordinate);
        ivs.clear();
        ivs.extend(
            active
                .iter()
                .map(|&o| (low_of(&obstacles[o]), high_of(&obstacles[o]))),
        );
        merge_intervals(&mut ivs, &mut merged);
        let span = freeze(&mut index, &merged, budget)?;
        index.strict.push((coordinate, span));
        for (o, ob) in obstacles.iter().enumerate() {
            if start_of(ob) == coordinate {
                active.push(o);
            }
        }
        let Some(&high) = coordinates.get(i + 1) else {
            continue;
        };
        ivs.clear();
        ivs.extend(
            active
                .iter()
                .map(|&o| (low_of(&obstacles[o]), high_of(&obstacles[o]))),
        );
        merge_intervals(&mut ivs, &mut merged);
        if !merged.is_empty() {
            let span = freeze(&mut index, &merged, budget)?;
            index.bands.push(Band {
                low: coordinate,
                high,
                intervals: span,
            });
        }
    }
    Ok(index)
}

fn index_lines(points: &[Point], horizontal: bool) -> HashMap<u64, Vec<u32>> {
    let mut lines: HashMap<u64, Vec<u32>> = HashMap::default();
    for (id, p) in points.iter().enumerate() {
        let fixed = if horizontal { p.y } else { p.x };
        lines.entry(num_key(fixed)).or_default().push(id as u32);
    }
    for line in lines.values_mut() {
        line.sort_by(|&a, &b| {
            let (pa, pb) = (points[a as usize], points[b as usize]);
            let d = if horizontal { pa.x - pb.x } else { pa.y - pb.y };
            ord(d).then(a.cmp(&b))
        });
    }
    lines
}

#[inline]
fn arc_order(points_to: impl Fn(u32) -> Point, a: &Arc, b: &Arc) -> std::cmp::Ordering {
    a.ori.cmp(&b.ori).then_with(|| {
        let (pa, pb) = (points_to(a.to), points_to(b.to));
        ord(or(pa.x - pb.x, || pa.y - pb.y)).then(a.to.cmp(&b.to))
    })
}

/// `derivePortalRanges` (in `left`, `right`, `bottom`, `top` order).
pub(crate) fn derive_portal_ranges(
    raw_bounds: RouterRect,
    raw_title: Option<RouterRect>,
) -> Result<Vec<PortalRange>, RouteErr> {
    let bounds = normalize_rect(raw_bounds)?;
    let title = match raw_title {
        Some(t) => Some(normalize_rect(t)?),
        None => None,
    };
    let vertical_low = js_max(
        bounds.top + ROUTE_CLEARANCE_PX,
        title.map_or(f64::NEG_INFINITY, |t| t.bottom) + ROUTE_CLEARANCE_PX,
    );
    let vertical_high = bounds.bottom - ROUTE_CLEARANCE_PX;
    let horizontal_low = bounds.left + ROUTE_CLEARANCE_PX;
    let horizontal_high = bounds.right - ROUTE_CLEARANCE_PX;
    let mut ranges = Vec::with_capacity(4);
    let range = |side, low, high| PortalRange {
        side,
        low,
        high,
        coordinate: None,
    };
    if vertical_low <= vertical_high {
        ranges.push(range(GridSide::Left, vertical_low, vertical_high));
        ranges.push(range(GridSide::Right, vertical_low, vertical_high));
    }
    if horizontal_low <= horizontal_high {
        ranges.push(range(GridSide::Bottom, horizontal_low, horizontal_high));
        if title.is_none_or(|t| t.bottom + ROUTE_CLEARANCE_PX <= bounds.top) {
            ranges.push(range(GridSide::Top, horizontal_low, horizontal_high));
        }
    }
    Ok(ranges)
}

/// The range for one side, as `derivePortalRanges(...).find(side)`.
pub(crate) fn portal_range(
    bounds: RouterRect,
    title: Option<RouterRect>,
    side: GridSide,
) -> Result<Option<PortalRange>, RouteErr> {
    Ok(derive_portal_ranges(bounds, title)?
        .into_iter()
        .find(|r| r.side == side))
}

/// `buildPairedPortal`.
pub(crate) fn build_paired_portal(
    owner: usize,
    owner_id: &str,
    bounds: RouterRect,
    title: Option<RouterRect>,
    side: GridSide,
    t: f64,
) -> Result<PairedPortal, RouteErr> {
    let range = portal_range(bounds, title, side)?;
    match range {
        Some(r) if !(t < r.low || t > r.high) => {}
        _ => {
            return Err(RouteErr::other(&format!(
                "Illegal {} portal for \"{}\" at {}",
                side.as_str(),
                owner_id,
                crate::dom::js_num(t)
            )))
        }
    }
    let boundary = match side {
        GridSide::Left => bounds.left,
        GridSide::Right => bounds.right,
        GridSide::Top => bounds.top,
        GridSide::Bottom => bounds.bottom,
    };
    let toward_low = matches!(side, GridSide::Left | GridSide::Top);
    let inward = if toward_low {
        boundary + ROUTE_CLEARANCE_PX
    } else {
        boundary - ROUTE_CLEARANCE_PX
    };
    let outward = if toward_low {
        boundary - ROUTE_CLEARANCE_PX
    } else {
        boundary + ROUTE_CLEARANCE_PX
    };
    let (interior, exterior) = if side.is_vertical() {
        (Point::new(inward, t), Point::new(outward, t))
    } else {
        (Point::new(t, inward), Point::new(t, outward))
    };
    Ok(PairedPortal {
        owner,
        side,
        tangential_coordinate: t,
        interior,
        exterior,
    })
}

/// `buildContainerRoutingTopology` with default caps.
pub(crate) fn build_container_topology(
    input: &ContainerTopologyInput,
) -> Result<Topology, RouteErr> {
    let max_bytes = DEFAULT_MAX_ROUTING_ESTIMATED_BYTES;
    let bounds = normalize_rect(input.bounds)?;
    let mut inflated = Vec::with_capacity(input.obstacles.len());
    for &o in input.obstacles {
        if let Some(r) = inflate_and_clip(o, &bounds)? {
            inflated.push(r);
        }
    }
    let obstacles = union_obstacles(&inflated);

    let mut records = Vec::with_capacity(4 + obstacles.len() * 4 + input.portal_ranges.len() * 2);
    corner_records(&bounds, &mut records);
    for o in &obstacles {
        corner_records(o, &mut records);
    }
    for r in input.portal_ranges {
        portal_records(r, &bounds, &mut records);
    }
    let seeds = canonical_records(&mut records);
    enforce_cap(
        estimated_topology_bytes(0, 0, obstacles.len(), 0),
        max_bytes,
        LimitReason::EstimatedMemory,
    )?;
    let mut budget = 0usize;
    let h_intervals = create_interval_index(&obstacles, true, &mut budget, max_bytes)?;
    let v_intervals = create_interval_index(&obstacles, false, &mut budget, max_bytes)?;
    let mut all = seeds.clone();
    for seed in &seeds {
        for side in 0..4u8 {
            let hit = ray_hit(seed.p, side, &bounds, &h_intervals, &v_intervals);
            if hit.x != seed.p.x || hit.y != seed.p.y {
                all.push(Rec {
                    p: hit,
                    kind: K_PROJECTION,
                    side,
                });
            }
        }
    }

    // buildVisibilityGraph
    let canonical = canonical_records(&mut all);
    enforce_cap(
        canonical.len() as f64,
        DEFAULT_MAX_VERTICES as f64,
        LimitReason::Vertex,
    )?;
    let points: Vec<Point> = canonical.iter().map(|r| r.p).collect();
    let n = points.len();
    let mut per: Vec<[Arc; 4]> = vec![
        [Arc {
            to: 0,
            ori: 0,
            len: 0.0
        }; 4];
        n
    ];
    let mut counts = vec![0u8; n];
    let h_lines = index_lines(&points, true);
    let v_lines = index_lines(&points, false);
    for (horizontal, lines) in [(true, &h_lines), (false, &v_lines)] {
        let intervals = if horizontal {
            &h_intervals
        } else {
            &v_intervals
        };
        let ori = if horizontal { 1 } else { 2 };
        for line in lines.values() {
            for w in line.windows(2) {
                let (a, b) = (points[w[0] as usize], points[w[1] as usize]);
                let (fixed, start, end) = if horizontal {
                    (a.y, a.x, b.x)
                } else {
                    (a.x, a.y, b.y)
                };
                if intervals.intersects(fixed, start, end) {
                    continue;
                }
                let len = (a.x - b.x).abs() + (a.y - b.y).abs();
                if len == 0.0 {
                    continue;
                }
                for (from, to) in [(w[0], w[1]), (w[1], w[0])] {
                    let c = &mut counts[from as usize];
                    per[from as usize][*c as usize] = Arc { to, ori, len };
                    *c += 1;
                }
            }
        }
    }
    let mut arc_start = Vec::with_capacity(n + 1);
    let mut arcs = Vec::with_capacity(n * 4);
    arc_start.push(0u32);
    for v in 0..n {
        let list = &mut per[v][..counts[v] as usize];
        list.sort_by(|a, b| arc_order(|id| points[id as usize], a, b));
        arcs.extend_from_slice(list);
        arc_start.push(arcs.len() as u32);
    }
    let adjacency_entries = arcs.len();
    enforce_cap(
        adjacency_entries as f64,
        (DEFAULT_MAX_VERTICES * MAX_VISIBILITY_ADJACENCY_PER_VERTEX) as f64,
        LimitReason::Adjacency,
    )?;
    let estimated_bytes = estimated_topology_bytes(
        n,
        adjacency_entries,
        obstacles.len(),
        h_intervals.interval_count + v_intervals.interval_count,
    );
    enforce_cap(estimated_bytes, max_bytes, LimitReason::EstimatedMemory)?;
    let mut point_ids = HashMap::with_capacity_and_hasher(n, Default::default());
    for (id, p) in points.iter().enumerate() {
        point_ids.insert(point_key(*p), id as u32);
    }
    Ok(Topology {
        bounds,
        points,
        arc_start,
        arcs,
        point_ids,
        h_lines,
        v_lines,
        adjacency_entries,
        h_intervals,
        v_intervals,
        estimated_bytes,
    })
}

/// `EndpointOverlayScratch` and the overlay it holds: the base topology
/// plus up to 32 endpoint vertices, with copied adjacency for the base
/// vertices that gained arcs.
#[derive(Default)]
pub(crate) struct Overlay {
    base_n: usize,
    pub added: Vec<Point>,
    /// Per base vertex: its override list, or `u32::MAX`.
    slot: Vec<u32>,
    touched: Vec<u32>,
    /// Override lists for touched base vertices then added vertices.
    lists: Vec<Vec<Arc>>,
    used_lists: usize,
    added_slot: Vec<u32>,
    added_keys: Vec<(u64, u64)>,
    pub estimated_bytes: f64,
    arc_keys: Vec<(u32, u32, u8)>,
    records: Vec<Rec>,
    line: Vec<u32>,
}

/// A topology with its current overlay, as the search reads it.
pub(crate) struct Graph<'a> {
    pub base: &'a Topology,
    pub ov: &'a Overlay,
}

impl Graph<'_> {
    #[inline]
    pub(crate) fn vertex_count(&self) -> usize {
        self.base.points.len() + self.ov.added.len()
    }

    #[inline]
    pub(crate) fn point(&self, id: u32) -> Point {
        let n = self.base.points.len();
        if (id as usize) < n {
            self.base.points[id as usize]
        } else {
            self.ov.added[id as usize - n]
        }
    }

    /// The arcs of `id` and, when they are the base graph's, the index of
    /// the first one in the base arc list (else `u32::MAX`).
    #[inline]
    pub(crate) fn arcs_indexed(&self, id: u32) -> (&[Arc], u32) {
        let n = self.base.points.len();
        let slot = if (id as usize) < n {
            self.ov.slot[id as usize]
        } else {
            self.ov.added_slot[id as usize - n]
        };
        if slot == u32::MAX {
            (self.base.arcs(id), self.base.arc_start[id as usize])
        } else {
            (&self.ov.lists[slot as usize], u32::MAX)
        }
    }

    #[inline]
    pub(crate) fn arcs(&self, id: u32) -> &[Arc] {
        let n = self.base.points.len();
        let slot = if (id as usize) < n {
            self.ov.slot[id as usize]
        } else {
            self.ov.added_slot[id as usize - n]
        };
        if slot == u32::MAX {
            self.base.arcs(id)
        } else {
            &self.ov.lists[slot as usize]
        }
    }

    pub(crate) fn vertex_id(&self, p: Point) -> Option<u32> {
        let key = point_key(p);
        if let Some(i) = self.ov.added_keys.iter().position(|k| *k == key) {
            return Some((self.base.points.len() + i) as u32);
        }
        self.base.point_ids.get(&key).copied()
    }
}

impl Overlay {
    fn reset(&mut self, base: &Topology) {
        if self.base_n != base.points.len() || self.slot.len() != base.points.len() {
            self.base_n = base.points.len();
            self.slot.clear();
            self.slot.resize(self.base_n, u32::MAX);
            self.touched.clear();
        }
        for &id in &self.touched {
            self.slot[id as usize] = u32::MAX;
        }
        self.touched.clear();
        self.added.clear();
        self.added_slot.clear();
        self.added_keys.clear();
        self.used_lists = 0;
        self.arc_keys.clear();
    }

    fn new_list(&mut self) -> u32 {
        if self.used_lists == self.lists.len() {
            self.lists.push(Vec::new());
        }
        let slot = self.used_lists;
        self.lists[slot].clear();
        self.used_lists += 1;
        slot as u32
    }

    /// The mutable arc list of `id`, copied from the base on first use.
    fn arcs_mut(&mut self, base: &Topology, id: u32) -> &mut Vec<Arc> {
        let n = base.points.len();
        let slot = if (id as usize) < n {
            let mut s = self.slot[id as usize];
            if s == u32::MAX {
                s = self.new_list();
                let list = &mut self.lists[s as usize];
                list.extend_from_slice(base.arcs(id));
                self.slot[id as usize] = s;
                self.touched.push(id);
            }
            s
        } else {
            self.added_slot[id as usize - n]
        };
        &mut self.lists[slot as usize]
    }

    /// `buildEndpointRoutingOverlay`.
    pub(crate) fn build(
        &mut self,
        base: &Topology,
        source: Point,
        target: Point,
        lane_points: &[Point],
    ) -> Result<(), RouteErr> {
        self.reset(base);
        let mut records = std::mem::take(&mut self.records);
        records.clear();
        records.push(Rec {
            p: source,
            kind: K_ENDPOINT,
            side: NO_SIDE,
        });
        records.push(Rec {
            p: target,
            kind: K_ENDPOINT,
            side: NO_SIDE,
        });
        for &p in lane_points {
            if !base.h_intervals.contains(p.y, p.x) {
                records.push(Rec {
                    p,
                    kind: K_LANE,
                    side: NO_SIDE,
                });
            }
        }
        for p in [
            Point::new(source.x, target.y),
            Point::new(target.x, source.y),
        ] {
            if !base.h_intervals.contains(p.y, p.x) {
                records.push(Rec {
                    p,
                    kind: K_PROJECTION,
                    side: NO_SIDE,
                });
            }
        }
        for r in 0..2 {
            let p = records[r].p;
            for side in 0..4u8 {
                let hit = ray_hit(p, side, &base.bounds, &base.h_intervals, &base.v_intervals);
                if hit.x != p.x || hit.y != p.y {
                    records.push(Rec {
                        p: hit,
                        kind: K_PROJECTION,
                        side,
                    });
                }
            }
        }
        // canonicalRecords, then drop base points (order is preserved).
        records.sort_by(rec_order);
        let n = base.points.len() as u32;
        for r in records.iter() {
            let p = Point::new(normalize_coordinate(r.p.x), normalize_coordinate(r.p.y));
            let key = point_key(p);
            // Skip a duplicate of an earlier record (kept first) or a base vertex.
            if self.added_keys.contains(&key) || base.point_ids.contains_key(&key) {
                continue;
            }
            self.added_keys.push(key);
            self.added.push(p);
        }
        self.records = records;
        enforce_cap(self.added.len() as f64, 32.0, LimitReason::Vertex)?;
        for _ in 0..self.added.len() {
            let s = self.new_list();
            self.added_slot.push(s);
        }

        let mut line = std::mem::take(&mut self.line);
        let added = std::mem::take(&mut self.added);
        for horizontal in [true, false] {
            let base_lines = if horizontal {
                &base.h_lines
            } else {
                &base.v_lines
            };
            let intervals = if horizontal {
                &base.h_intervals
            } else {
                &base.v_intervals
            };
            let ori = if horizontal { 1u8 } else { 2u8 };
            for ai in 0..added.len() {
                let fixed = if horizontal { added[ai].y } else { added[ai].x };
                let fixed_of = |p: &Point| if horizontal { p.y } else { p.x };
                // Each affected line once: skip if an earlier added vertex shares it.
                if added[..ai].iter().any(|p| fixed_of(p) == fixed) {
                    continue;
                }
                line.clear();
                if let Some(l) = base_lines.get(&num_key(fixed)) {
                    line.extend_from_slice(l);
                }
                for (j, p) in added.iter().enumerate() {
                    if fixed_of(p) == fixed {
                        line.push(n + j as u32);
                    }
                }
                let graph_point = |id: u32| {
                    if id < n {
                        base.points[id as usize]
                    } else {
                        added[(id - n) as usize]
                    }
                };
                line.sort_by(|&a, &b| {
                    let (pa, pb) = (graph_point(a), graph_point(b));
                    let d = if horizontal { pa.x - pb.x } else { pa.y - pb.y };
                    ord(d).then(a.cmp(&b))
                });
                for k in 1..line.len() {
                    let (a, b) = (line[k - 1], line[k]);
                    if a < n && b < n {
                        continue;
                    }
                    let (pa, pb) = (graph_point(a), graph_point(b));
                    let (start, end) = if horizontal {
                        (pa.x, pb.x)
                    } else {
                        (pa.y, pb.y)
                    };
                    if intervals.intersects(fixed, start, end) {
                        continue;
                    }
                    let len = (pa.x - pb.x).abs() + (pa.y - pb.y).abs();
                    if len == 0.0 {
                        continue;
                    }
                    for (from, to) in [(a, b), (b, a)] {
                        let key = (from, to, ori);
                        if self.arc_keys.contains(&key)
                            || (from < n
                                && base
                                    .arcs(from)
                                    .iter()
                                    .any(|arc| arc.to == to && arc.ori == ori))
                        {
                            continue;
                        }
                        self.arc_keys.push(key);
                        self.arcs_mut(base, from).push(Arc { to, ori, len });
                    }
                }
            }
        }
        self.line = line;
        // Sort every changed list.
        let graph_point = |id: u32| {
            if id < n {
                base.points[id as usize]
            } else {
                added[(id - n) as usize]
            }
        };
        for list in &mut self.lists[..self.used_lists] {
            list.sort_by(|a, b| arc_order(graph_point, a, b));
        }
        self.added = added;
        let adjacency_entries = base.adjacency_entries + self.arc_keys.len();
        enforce_cap(
            adjacency_entries as f64,
            (base.adjacency_entries + 64) as f64,
            LimitReason::Adjacency,
        )?;
        self.estimated_bytes = base.estimated_bytes
            + self.added.len() as f64 * 64.0
            + (adjacency_entries - base.adjacency_entries) as f64 * 56.0;
        Ok(())
    }
}
