//! `routerCompatibility.ts`: the deterministic corridor router, endpoint
//! attachments, self-loops, routing contexts, and routing-mode selection.

use super::constraint::{validate_container_segment, validate_same_container_route};
use super::ctx::{Cid, ContainerInfo, Ctx};
use super::geom::*;
use super::occupancy::RouteOccupancyIndex;
use super::planning::*;
use super::topology::*;
use super::types::*;
use super::{LimitReason, RouteErr};
use crate::grid::hash::HashMap;

const ROOT_OUTER_MARGIN: f64 = 24.0;
pub(crate) const SELF_LOOP_PORT_GAP: f64 = 18.0;
const SELF_LOOP_APPROACH: f64 = 14.0;
const SELF_LOOP_CORNER_CLEARANCE: f64 = 4.0;
const SELF_LOOP_TRACK_GAP: f64 = 18.0;
pub(crate) const SELF_LOOP_PORT_OFFSET_STEP: f64 = 4.0;
const MAX_PLANS_FOR_OVERLAP_AVOIDANCE: usize = 64;
const MAX_FAST_ROUTE_SEPARATION_STEPS: usize = 4;

/// `SegmentAttachment` (`GridAttachment` plus its owner). The orientation
/// is `V` exactly for `left`/`right` sides.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Attachment {
    pub owner: usize,
    pub port: Point,
    pub connect: Point,
    pub side: GridSide,
}

fn separate_route_from_occupied(
    route: &[Point],
    occupancy: &mut RouteOccupancyIndex,
    pair: u32,
    acceptable: impl Fn(&[Point]) -> bool,
) -> Option<Vec<Point>> {
    if !occupancy.conflicts_with_route(route, pair) {
        return Some(route.to_vec());
    }
    let points = normalize_polyline(route);
    for step in 1..=MAX_FAST_ROUTE_SEPARATION_STEPS {
        for sign in [1.0, -1.0] {
            let delta = sign * step as f64 * LANE_SEPARATION_PX;
            for index in 1..points.len().saturating_sub(2) {
                let vertical = points[index].x == points[index + 1].x;
                let shifted: Vec<Point> = points
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        if i == index || i == index + 1 {
                            if vertical {
                                Point::new(p.x + delta, p.y)
                            } else {
                                Point::new(p.x, p.y + delta)
                            }
                        } else {
                            *p
                        }
                    })
                    .collect();
                if !occupancy.conflicts_with_route(&shifted, pair) && acceptable(&shifted) {
                    return Some(shifted);
                }
            }
        }
    }
    None
}

fn terminal_stubs_are_long_enough(points: &[Point]) -> bool {
    let stub = |a: Point, b: Point| (a.x - b.x).abs() + (a.y - b.y).abs();
    let n = points.len();
    stub(points[0], points[1]) >= TERMINAL_APPROACH_PX
        && stub(points[n - 1], points[n - 2]) >= TERMINAL_APPROACH_PX
}

/// `boundedAlternativePortalCoordinates` (limit 3).
pub(crate) fn bounded_alternative_portal_coordinates(
    selected: f64,
    low: f64,
    high: f64,
    corridors: &[f64],
) -> Vec<f64> {
    let mut candidates: Vec<f64> = corridors
        .iter()
        .copied()
        .filter(|&c| c >= low && c <= high)
        .collect();
    candidates.sort_by(|&a, &b| ord(or((a - selected).abs() - (b - selected).abs(), || a - b)));
    candidates.push((low + high) / 2.0);
    candidates.push(low);
    candidates.push(high);
    let mut seen = vec![num_key(selected)];
    let mut alternatives = Vec::new();
    for c in candidates {
        if seen.contains(&num_key(c)) {
            continue;
        }
        seen.push(num_key(c));
        alternatives.push(c);
        if alternatives.len() == 3 {
            break;
        }
    }
    alternatives
}

/// `areExactlyAxisAligned`.
pub(crate) fn are_exactly_axis_aligned(a: Point, b: Point) -> bool {
    a.x == b.x || a.y == b.y
}

fn choose_intermediate(values: &[f64], start: f64, end: f64, variant: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|&a, &b| {
        ord(or(
            (a - start).abs() + (a - end).abs() - ((b - start).abs() + (b - end).abs()),
            || a - b,
        ))
    });
    let index = js_min(variant, js_max(0.0, sorted.len() as f64 - 1.0));
    if index >= 0.0 && (index as usize) < sorted.len() && index.fract() == 0.0 {
        sorted[index as usize]
    } else {
        (start + end) / 2.0
    }
}

fn dedupe_consecutive(points: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for &p in points {
        if out.last().is_none_or(|&l| !equal_point(l, p)) {
            out.push(p);
        }
    }
    out
}

fn route_not_found(message: String) -> RouteErr {
    RouteErr::grid(GridErrorCode::RouteNotFound, &message)
}

/// `routeWithinContainer`.
pub(crate) fn route_within_container(
    ctx: &Ctx,
    root: &ContainerInfo,
    container: Cid,
    start: &Attachment,
    end: &Attachment,
    variant: f64,
) -> Result<Vec<Point>, RouteErr> {
    let meta = container_meta(ctx, root, container)?;
    let mut points: Vec<Point> = vec![start.port, start.connect];
    let (sv, ev) = (start.side.is_vertical(), end.side.is_vertical());
    let (sc, ec) = (start.connect, end.connect);
    if sv && ev {
        if !equal_point(sc, ec) && (sc.x - ec.x).abs() > 1e-6 {
            let y = choose_intermediate(&meta.horizontal_corridors, sc.y, ec.y, variant);
            points.push(Point::new(sc.x, y));
            points.push(Point::new(ec.x, y));
        } else if !equal_point(sc, ec) && (sc.y - ec.y).abs() > 1e-6 && variant > 0.0 {
            let alternate: Vec<f64> = meta
                .vertical_corridors
                .iter()
                .copied()
                .filter(|&v| (v - sc.x).abs() > 1e-6)
                .collect();
            let values = if alternate.is_empty() {
                &meta.vertical_corridors
            } else {
                &alternate
            };
            let x = choose_intermediate(values, sc.x, ec.x, variant - 1.0);
            points.push(Point::new(x, sc.y));
            points.push(Point::new(x, ec.y));
        }
    } else if !sv && !ev {
        if !equal_point(sc, ec) && (sc.y - ec.y).abs() > 1e-6 {
            let x = choose_intermediate(&meta.vertical_corridors, sc.x, ec.x, variant);
            points.push(Point::new(x, sc.y));
            points.push(Point::new(x, ec.y));
        }
    } else if sv && !ev {
        points.push(Point::new(sc.x, ec.y));
    } else {
        points.push(Point::new(ec.x, sc.y));
    }
    points.push(ec);
    points.push(end.port);
    Ok(normalize_polyline(&dedupe_consecutive(&points)))
}

fn container_meta<'c>(
    ctx: &'c Ctx,
    root: &'c ContainerInfo,
    c: Cid,
) -> Result<&'c ContainerInfo, RouteErr> {
    if c == ctx.root() {
        return Ok(ctx.containers[c].as_ref().unwrap_or(root));
    }
    ctx.containers
        .get(c)
        .and_then(|m| m.as_ref())
        .ok_or_else(|| route_not_found(format!("Missing container layout \"{}\"", ctx.cid_str(c))))
}

/// `itemAttachment`.
pub(crate) fn item_attachment(
    ctx: &Ctx,
    owner: usize,
    side: GridSide,
    key: Option<&DemandKey>,
    container: Cid,
    demand_coords: &HashMap<DemandKey, f64>,
    coordinate: Option<f64>,
) -> Result<Attachment, RouteErr> {
    let item = match ctx.items[owner].as_ref() {
        Some(item) if item.container == container => item,
        _ => {
            return Err(route_not_found(format!(
                "Missing item metadata for \"{}\" in \"{}\"",
                ctx.nodes[owner].id,
                ctx.cid_str(container)
            )))
        }
    };
    let rect = ctx.rect(owner);
    let coord = coordinate
        .or_else(|| key.and_then(|k| demand_coords.get(k).copied()))
        .unwrap_or(if side.is_vertical() { rect.cy } else { rect.cx });
    let (port, connect) = match side {
        GridSide::Left => (
            Point::new(rect.left, coord),
            Point::new(item.left_corridor_x, coord),
        ),
        GridSide::Right => (
            Point::new(rect.right, coord),
            Point::new(item.right_corridor_x, coord),
        ),
        GridSide::Top => (
            Point::new(coord, rect.top),
            Point::new(coord, item.top_corridor_y),
        ),
        GridSide::Bottom => (
            Point::new(coord, rect.bottom),
            Point::new(coord, item.bottom_corridor_y),
        ),
    };
    Ok(Attachment {
        owner,
        port,
        connect,
        side,
    })
}

fn first_or_undefined(values: &[f64], last: bool) -> f64 {
    let v = if last { values.last() } else { values.first() };
    v.copied().unwrap_or(f64::NAN)
}

/// `boundaryAttachment` (the owner is the container group itself).
fn boundary_attachment(
    ctx: &Ctx,
    root: &ContainerInfo,
    container: Cid,
    side: GridSide,
    key: &DemandKey,
    demand_coords: &HashMap<DemandKey, f64>,
) -> Result<Attachment, RouteErr> {
    let (Some(owner), Ok(meta)) = (ctx.node(container), container_meta(ctx, root, container))
    else {
        return Err(route_not_found(format!(
            "Missing boundary metadata for \"{}\"",
            ctx.cid_str(container)
        )));
    };
    if ctx.containers[container].is_none() {
        return Err(route_not_found(format!(
            "Missing boundary metadata for \"{}\"",
            ctx.cid_str(container)
        )));
    }
    let rect = ctx.rect(owner);
    let coord = demand_coords
        .get(key)
        .copied()
        .unwrap_or(if side.is_vertical() { rect.cy } else { rect.cx });
    let (port, connect) = match side {
        GridSide::Left => (
            Point::new(rect.left, coord),
            Point::new(first_or_undefined(&meta.vertical_corridors, false), coord),
        ),
        GridSide::Right => (
            Point::new(rect.right, coord),
            Point::new(first_or_undefined(&meta.vertical_corridors, true), coord),
        ),
        GridSide::Top => (
            Point::new(coord, rect.top),
            Point::new(coord, first_or_undefined(&meta.horizontal_corridors, false)),
        ),
        GridSide::Bottom => (
            Point::new(coord, rect.bottom),
            Point::new(coord, first_or_undefined(&meta.horizontal_corridors, true)),
        ),
    };
    Ok(Attachment {
        owner,
        port,
        connect,
        side,
    })
}

/// `portalAttachment`.
pub(crate) fn portal_attachment(portal: &PairedPortal, interior: bool) -> Attachment {
    Attachment {
        owner: portal.owner,
        port: Point::new(
            (portal.interior.x + portal.exterior.x) / 2.0,
            (portal.interior.y + portal.exterior.y) / 2.0,
        ),
        connect: if interior {
            portal.interior
        } else {
            portal.exterior
        },
        side: portal.side,
    }
}

/// `groupBoundaryEndpointAttachment`.
pub(crate) fn group_boundary_endpoint_attachment(
    ctx: &Ctx,
    owner: usize,
    side: GridSide,
    key: &DemandKey,
    demand_coords: &HashMap<DemandKey, f64>,
) -> Result<Attachment, RouteErr> {
    if !ctx.is_group(owner) {
        return Err(route_not_found(format!(
            "Missing group endpoint \"{}\"",
            ctx.nodes[owner].id
        )));
    }
    let rect = ctx.rect(owner);
    let coordinate = demand_coords
        .get(key)
        .copied()
        .unwrap_or(if side.is_vertical() { rect.cy } else { rect.cx });
    let port = port_on(&rect, side, coordinate);
    let connect = Point::new(
        port.x
            + match side {
                GridSide::Left => TERMINAL_APPROACH_PX,
                GridSide::Right => -TERMINAL_APPROACH_PX,
                _ => 0.0,
            },
        port.y
            + match side {
                GridSide::Top => TERMINAL_APPROACH_PX,
                GridSide::Bottom => -TERMINAL_APPROACH_PX,
                _ => 0.0,
            },
    );
    Ok(Attachment {
        owner,
        port,
        connect,
        side,
    })
}

/// `combinePointChains`.
pub(crate) fn combine_point_chains(chains: &[&[Point]]) -> Vec<Point> {
    let mut points: Vec<Point> = Vec::new();
    for chain in chains {
        for &p in chain.iter() {
            if points.last().is_none_or(|&l| !equal_point(l, p)) {
                points.push(p);
            }
        }
    }
    normalize_polyline(&points)
}

fn route_self_loop(rect: &Rect, side: GridSide, index: f64, demand: f64) -> Vec<Point> {
    let depth = SELF_LOOP_APPROACH + (index + 1.0) * SELF_LOOP_TRACK_GAP;
    let offset = index * SELF_LOOP_PORT_OFFSET_STEP;
    let start = demand - SELF_LOOP_PORT_GAP / 2.0 - offset;
    let end = demand + SELF_LOOP_PORT_GAP / 2.0 + offset;
    let pts: Vec<Point> = match side {
        GridSide::Right => vec![
            Point::new(rect.right, start),
            Point::new(rect.right + SELF_LOOP_APPROACH, start),
            Point::new(rect.right + depth, start),
            Point::new(rect.right + depth, end),
            Point::new(rect.right + SELF_LOOP_APPROACH, end),
            Point::new(rect.right, end),
        ],
        GridSide::Left => vec![
            Point::new(rect.left, start),
            Point::new(rect.left - SELF_LOOP_APPROACH, start),
            Point::new(rect.left - depth, start),
            Point::new(rect.left - depth, end),
            Point::new(rect.left - SELF_LOOP_APPROACH, end),
            Point::new(rect.left, end),
        ],
        GridSide::Top => vec![
            Point::new(start, rect.top),
            Point::new(start, rect.top - SELF_LOOP_APPROACH),
            Point::new(start, rect.top - depth),
            Point::new(end, rect.top - depth),
            Point::new(end, rect.top - SELF_LOOP_APPROACH),
            Point::new(end, rect.top),
        ],
        GridSide::Bottom => vec![
            Point::new(start, rect.bottom),
            Point::new(start, rect.bottom + SELF_LOOP_APPROACH),
            Point::new(start, rect.bottom + depth),
            Point::new(end, rect.bottom + depth),
            Point::new(end, rect.bottom + SELF_LOOP_APPROACH),
            Point::new(end, rect.bottom),
        ],
    };
    normalize_polyline(&pts)
}

/// `labelAwareSelfLoopCandidates`.
pub(crate) fn label_aware_self_loop_candidates(
    rect: &Rect,
    side: GridSide,
    index: f64,
    demand: f64,
    req: &GridLabelSpanRequirement,
) -> Vec<Vec<Point>> {
    let base_depth = SELF_LOOP_APPROACH + (index + 1.0) * SELF_LOOP_TRACK_GAP;
    let offset = index * SELF_LOOP_PORT_OFFSET_STEP;
    let base_span = SELF_LOOP_PORT_GAP + offset * 2.0;
    let vertical = side.is_vertical();
    let span = js_max(
        base_span,
        (if vertical { req.cross } else { req.along })
            + GRID_LABEL_CLEARANCE * 2.0
            + GRID_LABEL_SPAN_MARGIN,
    );
    let depth = js_max(
        base_depth,
        (if vertical { req.along } else { req.cross }) / 2.0 + GRID_LABEL_CLEARANCE,
    );
    let interval = if vertical {
        [rect.top, rect.bottom]
    } else {
        [rect.left, rect.right]
    };
    let direct_start = demand - span / 2.0;
    let direct_end = demand + span / 2.0;
    if direct_start - interval[0] >= SELF_LOOP_CORNER_CLEARANCE
        && interval[1] - direct_end >= SELF_LOOP_CORNER_CLEARANCE
    {
        return vec![loop_points_exact(
            rect,
            side,
            &[
                (None, direct_start),
                (Some(depth), direct_start),
                (Some(depth), direct_end),
                (None, direct_end),
            ],
        )];
    }
    let port_start = demand - SELF_LOOP_PORT_GAP / 2.0 - offset;
    let port_end = demand + SELF_LOOP_PORT_GAP / 2.0 + offset;
    if port_start < interval[0] || port_end > interval[1] {
        return Vec::new();
    }
    let outer_start = demand - span / 2.0;
    let outer_end = demand + span / 2.0;
    let shoulder = js_max(SELF_LOOP_APPROACH, TERMINAL_APPROACH_PX);
    let shoulder_depth = js_max(
        depth,
        shoulder + (if vertical { req.along } else { req.cross }) / 2.0 + GRID_LABEL_CLEARANCE,
    );
    vec![loop_points_exact(
        rect,
        side,
        &[
            (None, port_start),
            (Some(shoulder), port_start),
            (Some(shoulder), outer_start),
            (Some(shoulder_depth), outer_start),
            (Some(shoulder_depth), outer_end),
            (Some(shoulder), outer_end),
            (Some(shoulder), port_end),
            (None, port_end),
        ],
    )]
}

/// A loop polyline given as (outward offset, coordinate along the side);
/// `None` is the side itself.
fn loop_points_exact(rect: &Rect, side: GridSide, pts: &[(Option<f64>, f64)]) -> Vec<Point> {
    let mapped: Vec<Point> = pts
        .iter()
        .map(|&(o, t)| {
            let edge = match side {
                GridSide::Right => o.map_or(rect.right, |o| rect.right + o),
                GridSide::Left => o.map_or(rect.left, |o| rect.left - o),
                GridSide::Top => o.map_or(rect.top, |o| rect.top - o),
                GridSide::Bottom => o.map_or(rect.bottom, |o| rect.bottom + o),
            };
            if side.is_vertical() {
                Point::new(edge, t)
            } else {
                Point::new(t, edge)
            }
        })
        .collect();
    normalize_polyline(&mapped)
}

/// `orderedSelfLoopSides`.
pub(crate) fn ordered_self_loop_sides(
    ctx: &Ctx,
    node: usize,
    counts: &HashMap<(usize, GridSide), usize>,
    self_loop_counts: &HashMap<(usize, GridSide), usize>,
) -> Vec<GridSide> {
    let mut sides: Vec<GridSide> = if ctx.is_group(node) && ctx.title(node).is_some() {
        vec![GridSide::Left, GridSide::Right, GridSide::Bottom]
    } else {
        vec![
            GridSide::Left,
            GridSide::Right,
            GridSide::Top,
            GridSide::Bottom,
        ]
    };
    let load = |s: GridSide| {
        counts.get(&(node, s)).copied().unwrap_or(0)
            + self_loop_counts.get(&(node, s)).copied().unwrap_or(0)
    };
    sides.sort_by_key(|&s| load(s));
    sides
}

/// `routeObstacleClearSelfLoop`.
pub(crate) fn route_obstacle_clear_self_loop(
    ctx: &Ctx,
    owner: usize,
    counts: &HashMap<(usize, GridSide), usize>,
    self_loop_counts: &HashMap<(usize, GridSide), usize>,
    label: Option<&GridLabelSpanRequirement>,
) -> Result<(Vec<Point>, GridSide, usize), RouteErr> {
    let rect = ctx.rect(owner);
    let mut obstacles: Vec<Rect> = Vec::new();
    for (i, node) in ctx.nodes.iter().enumerate() {
        if i != owner && !node.is_group && node.x.is_some() && node.y.is_some() {
            obstacles.push(ctx.rect(i));
        }
        if i != owner {
            if let Some(t) = node.group_title_rect {
                obstacles.push(Rect {
                    cx: (t.left + t.right) / 2.0,
                    cy: (t.top + t.bottom) / 2.0,
                    left: t.left,
                    right: t.right,
                    top: t.top,
                    bottom: t.bottom,
                });
            }
        }
    }
    for side in ordered_self_loop_sides(ctx, owner, counts, self_loop_counts) {
        let index = self_loop_counts.get(&(owner, side)).copied().unwrap_or(0);
        let demand = if side.is_vertical() { rect.cy } else { rect.cx };
        let candidates = match label {
            Some(req) => label_aware_self_loop_candidates(&rect, side, index as f64, demand, req),
            None => vec![route_self_loop(&rect, side, index as f64, demand)],
        };
        for points in candidates {
            if !obstacles
                .iter()
                .any(|o| polyline_intersects_rect(&points, o))
            {
                return Ok((points, side, index));
            }
        }
    }
    Err(route_not_found(format!(
        "No obstacle-clear self-loop route for \"{}\"",
        ctx.nodes[owner].id
    )))
}

/// `rootContainerMeta`: the synthetic root's layout when the caller has
/// none.
pub(crate) fn root_container_meta(ctx: &Ctx) -> ContainerInfo {
    let root = ctx.root();
    let (mut min_left, mut max_right, mut min_top, mut max_bottom) = (0.0, 0.0, 0.0, 0.0);
    let mut first = true;
    let mut horizontal: Vec<f64> = Vec::new();
    let mut vertical: Vec<f64> = Vec::new();
    for &i in &ctx.item_order {
        let item = ctx.items[i].as_ref().unwrap();
        if item.container != root {
            continue;
        }
        if first {
            min_left = item.cell_left;
            max_right = item.cell_left + item.cell_width;
            min_top = item.cell_top;
            max_bottom = item.cell_top + item.cell_height;
            first = false;
        } else {
            min_left = js_min(min_left, item.cell_left);
            max_right = js_max(max_right, item.cell_left + item.cell_width);
            min_top = js_min(min_top, item.cell_top);
            max_bottom = js_max(max_bottom, item.cell_top + item.cell_height);
        }
    }
    let add = |set: &mut Vec<f64>, v: f64| {
        if !set.iter().any(|&o| num_key(o) == num_key(v)) {
            set.push(v);
        }
    };
    add(&mut horizontal, min_top - ROOT_OUTER_MARGIN);
    add(&mut horizontal, max_bottom + ROOT_OUTER_MARGIN);
    add(&mut vertical, min_left - ROOT_OUTER_MARGIN);
    add(&mut vertical, max_right + ROOT_OUTER_MARGIN);
    for &i in &ctx.item_order {
        let item = ctx.items[i].as_ref().unwrap();
        if item.container != root {
            continue;
        }
        add(&mut horizontal, item.top_corridor_y);
        add(&mut horizontal, item.bottom_corridor_y);
        add(&mut vertical, item.left_corridor_x);
        add(&mut vertical, item.right_corridor_x);
    }
    sort_numbers(&mut vertical);
    sort_numbers(&mut horizontal);
    ContainerInfo {
        left: min_left - ROOT_OUTER_MARGIN,
        top: min_top - ROOT_OUTER_MARGIN,
        width: max_right - min_left + ROOT_OUTER_MARGIN * 2.0,
        height: max_bottom - min_top + ROOT_OUTER_MARGIN * 2.0,
        vertical_corridors: vertical,
        horizontal_corridors: horizontal,
    }
}

fn container_bounds(ctx: &Ctx, root: &ContainerInfo, c: Cid) -> Result<RouterRect, RouteErr> {
    let container = container_meta(ctx, root, c)?;
    if c == ctx.root() {
        let items: Vec<_> = ctx
            .item_order
            .iter()
            .map(|&i| ctx.items[i].as_ref().unwrap())
            .filter(|item| item.container == c)
            .collect();
        if !items.is_empty() {
            let fold = |init: f64,
                        f: &dyn Fn(f64, f64) -> f64,
                        g: &dyn Fn(&super::ctx::ItemInfo) -> f64| {
                items.iter().fold(init, |acc, item| f(acc, g(item)))
            };
            return Ok(RouterRect {
                left: fold(f64::INFINITY, &js_min, &|i| i.cell_left) - ROOT_OUTER_MARGIN,
                right: fold(f64::NEG_INFINITY, &js_max, &|i| i.cell_left + i.cell_width)
                    + ROOT_OUTER_MARGIN,
                top: fold(f64::INFINITY, &js_min, &|i| i.cell_top) - ROOT_OUTER_MARGIN,
                bottom: fold(f64::NEG_INFINITY, &js_max, &|i| i.cell_top + i.cell_height)
                    + ROOT_OUTER_MARGIN,
            });
        }
        return Ok(RouterRect {
            left: container.left,
            right: container.left + container.width,
            top: container.top,
            bottom: container.top + container.height,
        });
    }
    let Some(owner) = ctx.node(c) else {
        return Err(route_not_found(format!(
            "Missing container owner \"{}\"",
            ctx.cid_str(c)
        )));
    };
    let b = ctx.rect(owner);
    Ok(RouterRect {
        left: b.left + ROUTE_CLEARANCE_PX,
        right: b.right - ROUTE_CLEARANCE_PX,
        top: b.top + ROUTE_CLEARANCE_PX,
        bottom: b.bottom - ROUTE_CLEARANCE_PX,
    })
}

fn portal_coordinate(bounds: &RouterRect, side: GridSide, interior: bool) -> f64 {
    let boundary = match side {
        GridSide::Left => bounds.left,
        GridSide::Right => bounds.right,
        GridSide::Top => bounds.top,
        GridSide::Bottom => bounds.bottom,
    };
    let toward = if matches!(side, GridSide::Left | GridSide::Top) {
        1.0
    } else {
        -1.0
    };
    boundary + toward * ROUTE_CLEARANCE_PX * (if interior { 1.0 } else { -1.0 })
}

fn container_portal_ranges(ctx: &Ctx, c: Cid) -> Result<Vec<PortalRange>, RouteErr> {
    let mut ranges = Vec::new();
    if let Some(owner) = ctx.node(c) {
        let bounds = ctx.rect(owner).router();
        for mut r in derive_portal_ranges(bounds, ctx.title(owner))? {
            r.coordinate = Some(portal_coordinate(&bounds, r.side, true));
            ranges.push(r);
        }
    }
    if let Some(children) = ctx.children.get(c) {
        for &child in children {
            if !ctx.is_group(child) {
                continue;
            }
            let bounds = ctx.rect(child).router();
            for mut r in derive_portal_ranges(bounds, ctx.title(child))? {
                r.coordinate = Some(portal_coordinate(&bounds, r.side, false));
                ranges.push(r);
            }
        }
    }
    Ok(ranges)
}

/// `GridRoutingContext`.
pub(crate) struct RoutingContext {
    pub topologies: Vec<Option<Topology>>,
    pub fallback: Vec<Option<LimitReason>>,
    pub search_budget: f64,
    pub base_estimated_bytes: f64,
}

/// `buildRoutingContext`.
pub(crate) fn build_routing_context(
    ctx: &Ctx,
    root: &ContainerInfo,
    container_ids: &[Cid],
) -> Result<RoutingContext, RouteErr> {
    let n = ctx.nodes.len() + 2;
    let mut context = RoutingContext {
        topologies: (0..n).map(|_| None).collect(),
        fallback: vec![None; n],
        search_budget: 0.0,
        base_estimated_bytes: 0.0,
    };
    let mut ids: Vec<Cid> = Vec::new();
    for &c in container_ids {
        if !ids.contains(&c) {
            ids.push(c);
        }
    }
    ids.sort_by(|&a, &b| compare_code_units(ctx.cid_str(a), ctx.cid_str(b)));
    let mut estimated = 0.0;
    for c in ids {
        let mut obstacles: Vec<RouterRect> = ctx
            .children
            .get(c)
            .map(|ch| ch.iter().map(|&i| ctx.rect(i).router()).collect())
            .unwrap_or_default();
        if let Some(t) = ctx.node(c).and_then(|o| ctx.title(o)) {
            obstacles.push(t);
        }
        let bounds = container_bounds(ctx, root, c)?;
        let portal_ranges = container_portal_ranges(ctx, c)?;
        match build_container_topology(&ContainerTopologyInput {
            bounds,
            obstacles: &obstacles,
            portal_ranges: &portal_ranges,
        }) {
            Ok(topology) => {
                if estimated + topology.estimated_bytes > DEFAULT_MAX_ROUTING_ESTIMATED_BYTES {
                    context.fallback[c] = Some(LimitReason::EstimatedMemory);
                    continue;
                }
                estimated += topology.estimated_bytes;
                context.base_estimated_bytes = estimated;
                context.topologies[c] = Some(topology);
            }
            Err(RouteErr::Limit { reason, .. }) => context.fallback[c] = Some(reason),
            Err(e) => return Err(e),
        }
    }
    Ok(context)
}

/// `compatibilityLcaAttachments`.
pub(crate) fn compatibility_lca_attachments(
    ctx: &Ctx,
    root: &ContainerInfo,
    plan: &Plan,
    demand_coords: &HashMap<DemandKey, f64>,
) -> Result<(Attachment, Attachment), RouteErr> {
    let one = |role: u8| -> Result<Attachment, RouteErr> {
        let endpoint = plan.endpoint(role);
        let index = endpoint.chain.len() - 1;
        let fin = &endpoint.chain[index];
        let key = plan.key(role, index);
        let mut a = if endpoint.boundary {
            boundary_attachment(ctx, root, plan.lca, fin.side, &key, demand_coords)?
        } else {
            item_attachment(
                ctx,
                fin.owner,
                fin.side,
                Some(&key),
                plan.lca,
                demand_coords,
                None,
            )?
        };
        a.owner = fin.owner;
        Ok(a)
    };
    let start = one(ROLE_SOURCE)?;
    let end = one(ROLE_TARGET)?;
    Ok((start, end))
}

/// `compatibilityHierarchyAttachments`: (container, start, end) per
/// boundary of an endpoint chain.
pub(crate) fn compatibility_hierarchy_attachments(
    ctx: &Ctx,
    root: &ContainerInfo,
    plan: &Plan,
    role: u8,
    demand_coords: &HashMap<DemandKey, f64>,
) -> Result<Vec<(Cid, Attachment, Attachment)>, RouteErr> {
    let chain = &plan.endpoint(role).chain;
    let mut out = Vec::new();
    for index in 0..chain.len().saturating_sub(1) {
        let from = &chain[index];
        let to = &chain[index + 1];
        let start = item_attachment(
            ctx,
            from.owner,
            from.side,
            Some(&plan.key(role, index)),
            to.owner,
            demand_coords,
            None,
        )?;
        let end = boundary_attachment(
            ctx,
            root,
            to.owner,
            to.side,
            &plan.key(role, index + 1),
            demand_coords,
        )?;
        out.push((to.owner, start, end));
    }
    Ok(out)
}

fn compatibility_plan_is_valid(
    ctx: &Ctx,
    root: &ContainerInfo,
    plan: &Plan,
    demand_coords: &HashMap<DemandKey, f64>,
) -> Result<bool, RouteErr> {
    let valid = |c: Cid, s: &Attachment, e: &Attachment| -> Result<bool, RouteErr> {
        let route = route_within_container(ctx, root, c, s, e, plan.lane_index)?;
        Ok(validate_container_segment(
            ctx,
            &route,
            Some(s.owner),
            Some(e.owner),
            c,
        ))
    };
    for role in [ROLE_SOURCE, ROLE_TARGET] {
        for (c, s, e) in compatibility_hierarchy_attachments(ctx, root, plan, role, demand_coords)?
        {
            if !valid(c, &s, &e)? {
                return Ok(false);
            }
        }
    }
    let (s, e) = compatibility_lca_attachments(ctx, root, plan, demand_coords)?;
    valid(plan.lca, &s, &e)
}

/// `PreparedRoutingModes`.
pub(crate) struct RoutingModes {
    pub overlap_avoidance: bool,
    pub fast_routes: Vec<Option<Vec<Point>>>,
    pub sparse_hierarchy: Vec<bool>,
    pub sparse_lca: Vec<bool>,
    pub routed_containers: Vec<Cid>,
    pub occupancy: Vec<Option<RouteOccupancyIndex>>,
}

/// `prepareRoutingModes` with the production options.
pub(crate) fn prepare_routing_modes(
    ctx: &Ctx,
    root: &ContainerInfo,
    prepared: &Prepared,
) -> Result<RoutingModes, RouteErr> {
    let plans = &prepared.plans;
    let dc = &prepared.demand_coords;
    let isolated = |p: &Plan| {
        prepared.incident.get(&p.start).copied().unwrap_or(0) == p.bundle_size
            && prepared.incident.get(&p.end).copied().unwrap_or(0) == p.bundle_size
    };
    let ancestor_endpoint = |p: &Plan| {
        (ctx.is_group(p.start) && ctx.is_ancestor_group(p.start, p.end))
            || (ctx.is_group(p.end) && ctx.is_ancestor_group(p.end, p.start))
    };
    let n = ctx.nodes.len() + 2;
    let mut fast_routes: Vec<Option<Vec<Point>>> = vec![None; plans.len()];
    let mut occupancy: Vec<Option<RouteOccupancyIndex>> = (0..n).map(|_| None).collect();
    let overlap_avoidance = plans.len() <= MAX_PLANS_FOR_OVERLAP_AVOIDANCE;
    for (pi, plan) in plans.iter().enumerate() {
        if !prepared.eligible[pi] || prepared.coordinated[pi] {
            continue;
        }
        let Some((sources, targets)) = prepared.candidates[pi].as_ref() else {
            continue;
        };
        if plan.bundle_size != 1 || sources.is_empty() || targets.is_empty() {
            continue;
        }
        let (s, e) = compatibility_lca_attachments(ctx, root, plan, dc)?;
        let route = route_within_container(ctx, root, plan.lca, &s, &e, plan.lane_index)?;
        let normalized = normalize_polyline(&route);
        let (Some(&first), Some(&last)) = (normalized.first(), normalized.last()) else {
            continue;
        };
        if !sources
            .iter()
            .any(|c| c.port.x == first.x && c.port.y == first.y)
            || !targets
                .iter()
                .any(|c| c.port.x == last.x && c.port.y == last.y)
        {
            continue;
        }
        let lower = (first.x - last.x).abs() + (first.y - last.y).abs();
        if !validate_same_container_route(ctx, &route, plan.start, plan.end, plan.lca) {
            continue;
        }
        if manhattan_length(&normalized) != lower {
            continue;
        }
        let occ = occupancy[plan.lca].get_or_insert_with(RouteOccupancyIndex::default);
        let conflicting = occ.conflicts_with_route(&normalized, plan.pair);
        if conflicting && overlap_avoidance {
            continue;
        }
        let separated = separate_route_from_occupied(&normalized, occ, plan.pair, |candidate| {
            terminal_stubs_are_long_enough(candidate)
                && manhattan_length(candidate) == lower
                && validate_same_container_route(ctx, candidate, plan.start, plan.end, plan.lca)
        });
        let final_route = separated.unwrap_or(route);
        occ.add(&final_route, plan.pair);
        fast_routes[pi] = Some(final_route);
    }
    let mut sparse_candidate = vec![false; plans.len()];
    for (pi, plan) in plans.iter().enumerate() {
        sparse_candidate[pi] = !prepared.eligible[pi]
            && !plan.is_self_loop()
            && (plan.bundle_size > 1
                || isolated(plan)
                || !compatibility_plan_is_valid(ctx, root, plan, dc)?);
    }
    let mut overlapping = vec![false; plans.len()];
    if overlap_avoidance {
        let mut planning: Vec<Option<RouteOccupancyIndex>> = (0..n).map(|_| None).collect();
        for &pi in &prepared.ordered {
            let plan = &plans[pi];
            if prepared.eligible[pi]
                || plan.is_self_loop()
                || ancestor_endpoint(plan)
                || sparse_candidate[pi]
            {
                continue;
            }
            let (s, e) = compatibility_lca_attachments(ctx, root, plan, dc)?;
            let route = route_within_container(ctx, root, plan.lca, &s, &e, plan.lane_index)?;
            let occ = planning[plan.lca].get_or_insert_with(RouteOccupancyIndex::default);
            if occ.conflicts_with_route(&route, plan.pair) {
                overlapping[pi] = true;
            } else {
                occ.add(&route, plan.pair);
            }
        }
    }
    let sparse_hierarchy: Vec<bool> = (0..plans.len())
        .map(|pi| sparse_candidate[pi] || overlapping[pi])
        .collect();
    let sparse_lca: Vec<bool> = (0..plans.len())
        .map(|pi| sparse_hierarchy[pi] || ancestor_endpoint(&plans[pi]))
        .collect();
    let mut routed_containers = Vec::new();
    for (pi, plan) in plans.iter().enumerate() {
        if (prepared.eligible[pi] && fast_routes[pi].is_none())
            || sparse_lca[pi]
            || plan.is_self_loop()
        {
            routed_containers.push(plan.lca);
            for e in plan
                .source
                .chain
                .iter()
                .skip(1)
                .chain(plan.target.chain.iter().skip(1))
            {
                routed_containers.push(e.owner);
            }
        }
    }
    Ok(RoutingModes {
        overlap_avoidance,
        fast_routes,
        sparse_hierarchy,
        sparse_lca,
        routed_containers,
        occupancy,
    })
}
