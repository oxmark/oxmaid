//! `routerPlanning.ts`: hierarchy chains, bundle lanes, endpoint demand,
//! port coordinates, and the route order.

use super::ctx::{Cid, Ctx};
use super::geom::*;
use super::topology::{EDGE_CLEARANCE_PX, ROUTE_CLEARANCE_PX};
use super::types::{GridErrorCode, GridSide, Point};
use super::RouteErr;
use crate::grid::hash::HashMap;

const MIN_PORT_SEPARATION_PX: f64 = 4.0;
pub(crate) const TERMINAL_APPROACH_PX: f64 = 20.0;
pub(crate) const LANE_SEPARATION_PX: f64 = 8.0;

const SIDES: [GridSide; 4] = [
    GridSide::Right,
    GridSide::Bottom,
    GridSide::Left,
    GridSide::Top,
];

pub(crate) const ROLE_SOURCE: u8 = 0;
pub(crate) const ROLE_TARGET: u8 = 1;

/// A `demandKey`: `JSON.stringify([edgeId, role, ownerId, side])`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DemandKey {
    pub edge: u32,
    pub role: u8,
    pub owner: u32,
    pub side: GridSide,
}

/// `EdgeEndpointEntry`.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub owner: usize,
    pub side: GridSide,
    pub opposite_coord: f64,
    pub preferred_coord: f64,
    pub compact_portal: bool,
    pub ambiguous_sides: Option<Vec<GridSide>>,
}

/// `EdgeEndpointPlan`.
#[derive(Clone, Debug)]
pub(crate) struct EndpointPlan {
    pub chain: Vec<Entry>,
    /// `finalKind === 'boundary'`.
    pub boundary: bool,
}

/// `EdgeRoutePlan`.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub edge: usize,
    pub start: usize,
    pub end: usize,
    pub lca: Cid,
    pub source: EndpointPlan,
    pub target: EndpointPlan,
    pub lane_index: f64,
    pub lane_offset: f64,
    pub bundle_size: usize,
    /// The interned `pairKey`.
    pub pair: u32,
}

impl Plan {
    pub(crate) fn key(&self, role: u8, index: usize) -> DemandKey {
        let chain = if role == ROLE_SOURCE {
            &self.source.chain
        } else {
            &self.target.chain
        };
        DemandKey {
            edge: self.edge as u32,
            role,
            owner: chain[index].owner as u32,
            side: chain[index].side,
        }
    }

    pub(crate) fn endpoint(&self, role: u8) -> &EndpointPlan {
        if role == ROLE_SOURCE {
            &self.source
        } else {
            &self.target
        }
    }

    pub(crate) fn is_self_loop(&self) -> bool {
        self.start == self.end
    }
}

/// `EndpointCandidate`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EndpointCandidate {
    pub side: GridSide,
    pub port: Point,
    pub connect: Point,
    pub rank: f64,
    pub on_assigned_side: Option<bool>,
}

pub(crate) struct Prepared {
    pub plans: Vec<Plan>,
    pub eligible: Vec<bool>,
    pub ordered: Vec<usize>,
    pub demand_coords: HashMap<DemandKey, f64>,
    pub candidates: Vec<Option<(Vec<EndpointCandidate>, Vec<EndpointCandidate>)>>,
    pub incident: HashMap<usize, usize>,
    pub coordinated: Vec<bool>,
}

pub(crate) fn side_order(side: GridSide) -> u8 {
    match side {
        GridSide::Right => 0,
        GridSide::Bottom => 1,
        GridSide::Left => 2,
        GridSide::Top => 3,
    }
}

fn preferred_side(ctx: &Ctx, node: usize, toward: Point) -> GridSide {
    let rect = ctx.rect(node);
    let dx = toward.x - rect.cx;
    let dy = toward.y - rect.cy;
    let avoid_top = ctx.is_group(node) && ctx.title(node).is_some();
    if dx.abs() >= dy.abs() {
        return if dx >= 0.0 {
            GridSide::Right
        } else {
            GridSide::Left
        };
    }
    if dy >= 0.0 {
        return GridSide::Bottom;
    }
    if avoid_top {
        return if dx >= 0.0 {
            GridSide::Right
        } else {
            GridSide::Left
        };
    }
    GridSide::Top
}

fn common_container(ctx: &Ctx, source: usize, target: usize) -> Cid {
    if ctx.is_group(source) && ctx.is_ancestor_group(source, target) {
        return ctx.info[source].parent;
    }
    if ctx.is_group(target) && ctx.is_ancestor_group(target, source) {
        return ctx.info[target].parent;
    }
    let target_chain = ctx.container_chain(target);
    for c in ctx.container_chain(source) {
        if target_chain.contains(&c) {
            return c;
        }
    }
    ctx.root()
}

fn opposite_coord_for(rect: &Rect, side: GridSide) -> f64 {
    if side.is_vertical() {
        rect.cy
    } else {
        rect.cx
    }
}

pub(crate) fn side_midpoint(rect: &Rect, side: GridSide) -> Point {
    match side {
        GridSide::Left => Point::new(rect.left, rect.cy),
        GridSide::Right => Point::new(rect.right, rect.cy),
        GridSide::Top => Point::new(rect.cx, rect.top),
        GridSide::Bottom => Point::new(rect.cx, rect.bottom),
    }
}

fn tangential(p: Point, side: GridSide) -> f64 {
    if side.is_vertical() {
        p.y
    } else {
        p.x
    }
}

fn build_endpoint_plan(
    ctx: &Ctx,
    endpoint: usize,
    other: usize,
    lca: Cid,
) -> Result<EndpointPlan, RouteErr> {
    let mut chain: Vec<Entry> = Vec::new();
    let endpoint_rect = ctx.rect(endpoint);
    let other_rect = ctx.rect(other);
    let other_center = Point::new(
        ctx.nodes[other].x.unwrap_or(0.0),
        ctx.nodes[other].y.unwrap_or(0.0),
    );
    let mut current = endpoint;
    loop {
        let parent_id = ctx.info[current].parent;
        let parent = ctx.node(parent_id);
        let cx = ctx.nodes[current].x.unwrap_or(0.0);
        let cy = ctx.nodes[current].y.unwrap_or(0.0);
        let dx = other_center.x - cx;
        let dy = other_center.y - cy;
        let own_title = if ctx.is_group(current) {
            ctx.title(current)
        } else {
            None
        };
        let top_blocked = own_title
            .or_else(|| parent.and_then(|p| ctx.title(p)))
            .is_some();
        let tie = dy < 0.0 && dx.abs() <= PIXEL_EPSILON && top_blocked;
        let mut direct = Vec::new();
        if (dx.abs() - dy.abs()).abs() <= PIXEL_EPSILON && dx.abs() > PIXEL_EPSILON {
            direct.push(if dx >= 0.0 {
                GridSide::Right
            } else {
                GridSide::Left
            });
            direct.push(if dy >= 0.0 {
                GridSide::Bottom
            } else {
                GridSide::Top
            });
        }
        let ambiguous: Vec<GridSide> = if tie {
            vec![GridSide::Left, GridSide::Right]
        } else {
            direct
        }
        .into_iter()
        .filter(|&c| c != GridSide::Top || !top_blocked)
        .collect();
        let mut side = preferred_side(ctx, current, other_center);
        if side == GridSide::Top && parent.and_then(|p| ctx.title(p)).is_some() {
            side = if dx >= 0.0 {
                GridSide::Right
            } else {
                GridSide::Left
            };
        }
        chain.push(Entry {
            owner: current,
            side,
            opposite_coord: opposite_coord_for(&other_rect, side),
            preferred_coord: opposite_coord_for(&endpoint_rect, side),
            compact_portal: current != endpoint,
            ambiguous_sides: (ambiguous.len() > 1).then_some(ambiguous),
        });
        if ctx.is_group(current) && current == lca && ctx.is_ancestor_group(current, other) {
            return Ok(EndpointPlan {
                chain,
                boundary: true,
            });
        }
        if parent_id == lca {
            return Ok(EndpointPlan {
                chain,
                boundary: false,
            });
        }
        match parent {
            Some(p) if ctx.is_group(p) => current = p,
            _ => {
                return Err(RouteErr::grid(
                    GridErrorCode::InvalidContainment,
                    &format!("Missing parent group \"{}\"", parent_id_str(ctx, current)),
                ))
            }
        }
    }
}

fn parent_id_str(ctx: &Ctx, node: usize) -> String {
    ctx.nodes[node]
        .parent_id
        .clone()
        .unwrap_or_else(|| super::types::ROOT_CONTAINER_ID.to_string())
}

/// `endpointPairKey`.
pub(crate) fn endpoint_pair_key(start: &str, end: &str) -> String {
    if compare_code_units(start, end).is_lt() {
        format!("{start}|{end}")
    } else {
        format!("{end}|{start}")
    }
}

/// Interns pair keys.
#[derive(Default)]
pub(crate) struct Interner {
    map: HashMap<String, u32>,
}

impl Interner {
    pub(crate) fn intern(&mut self, key: String) -> u32 {
        let n = self.map.len() as u32;
        *self.map.entry(key).or_insert(n)
    }
}

fn sum_reserved(
    reserved: &HashMap<(usize, GridSide), usize>,
    entries: &[&Entry],
    side: GridSide,
) -> f64 {
    entries
        .iter()
        .map(|e| *reserved.get(&(e.owner, side)).unwrap_or(&0))
        .sum::<usize>() as f64
}

/// `sideInterval`.
pub(crate) fn side_interval(ctx: &Ctx, owner: usize, side: GridSide) -> Option<(f64, f64)> {
    let rect = ctx.rect(owner);
    let title = ctx.title(owner);
    if side == GridSide::Top && title.is_some() {
        return None;
    }
    let mut low = if side.is_vertical() {
        rect.top + ROUTE_CLEARANCE_PX
    } else {
        rect.left + ROUTE_CLEARANCE_PX
    };
    let high = if side.is_vertical() {
        rect.bottom - ROUTE_CLEARANCE_PX
    } else {
        rect.right - ROUTE_CLEARANCE_PX
    };
    if let (true, Some(t)) = (side.is_vertical(), title) {
        low = js_max(low, t.bottom + ROUTE_CLEARANCE_PX);
    }
    (low <= high).then_some((low, high))
}

fn resolve_ambiguous_sides(ctx: &Ctx, plans: &mut [Plan], edge_ids: &[&str]) {
    let mut reserved: HashMap<(usize, GridSide), usize> = HashMap::default();
    for plan in plans.iter() {
        for e in plan.source.chain.iter().chain(&plan.target.chain) {
            if e.ambiguous_sides.is_none() {
                *reserved.entry((e.owner, e.side)).or_insert(0) += 1;
            }
        }
    }
    let mut endpoints: Vec<(usize, u8, String)> = Vec::with_capacity(plans.len() * 2);
    for (pi, plan) in plans.iter().enumerate() {
        let start = &ctx.nodes[plan.start].id;
        let end = &ctx.nodes[plan.end].id;
        let id = edge_ids[plan.edge];
        endpoints.push((pi, ROLE_SOURCE, format!("{start}|{end}|{id}|source")));
        endpoints.push((pi, ROLE_TARGET, format!("{start}|{end}|{id}|target")));
    }
    endpoints.sort_by(|a, b| compare_code_units(&a.2, &b.2));
    for (pi, role, _) in endpoints {
        let endpoint = if role == ROLE_SOURCE {
            &mut plans[pi].source
        } else {
            &mut plans[pi].target
        };
        let ambiguous: Vec<usize> = (0..endpoint.chain.len())
            .filter(|&i| endpoint.chain[i].ambiguous_sides.is_some())
            .collect();
        if ambiguous.is_empty() {
            continue;
        }
        let entries: Vec<&Entry> = ambiguous.iter().map(|&i| &endpoint.chain[i]).collect();
        let mut legal: Vec<GridSide> = SIDES
            .into_iter()
            .filter(|&side| {
                entries
                    .iter()
                    .all(|e| e.ambiguous_sides.as_ref().unwrap().contains(&side))
                    && entries
                        .iter()
                        .all(|e| side_interval(ctx, e.owner, side).is_some())
            })
            .collect();
        let first_side = entries[0].side;
        legal.sort_by(|&a, &b| {
            ord(or(
                sum_reserved(&reserved, &entries, a) - sum_reserved(&reserved, &entries, b),
                || ((a != first_side) as i32 - (b != first_side) as i32) as f64,
            ))
        });
        let Some(&selected) = legal.first() else {
            continue;
        };
        for &i in &ambiguous {
            let e = &mut endpoint.chain[i];
            e.side = selected;
            *reserved.entry((e.owner, selected)).or_insert(0) += 1;
            e.preferred_coord = opposite_coord_for(&ctx.rect(e.owner), selected);
        }
    }
    for plan in plans.iter_mut() {
        let (Some(sf), Some(tf)) = (plan.source.chain.last(), plan.target.chain.last()) else {
            continue;
        };
        let source_point = side_midpoint(&ctx.rect(sf.owner), sf.side);
        let target_point = side_midpoint(&ctx.rect(tf.owner), tf.side);
        for e in &mut plan.source.chain {
            e.opposite_coord = tangential(target_point, e.side);
        }
        for e in &mut plan.target.chain {
            e.opposite_coord = tangential(source_point, e.side);
        }
    }
}

fn collect_route_plans(
    ctx: &Ctx,
    edges: &[super::types::GridEdge],
    pairs: &mut Interner,
) -> Result<Vec<Plan>, RouteErr> {
    // buildPairLanes
    let mut by_pair: Vec<(String, Vec<usize>)> = Vec::new();
    let mut by_pair_index: HashMap<String, usize> = HashMap::default();
    for (i, edge) in edges.iter().enumerate() {
        let (Some(s), Some(e)) = (edge.start.as_deref(), edge.end.as_deref()) else {
            continue;
        };
        if s.is_empty() || e.is_empty() {
            continue;
        }
        let key = endpoint_pair_key(s, e);
        match by_pair_index.get(&key) {
            Some(&k) => by_pair[k].1.push(i),
            None => {
                by_pair_index.insert(key.clone(), by_pair.len());
                by_pair.push((key, vec![i]));
            }
        }
    }
    let mut lanes: HashMap<&str, (f64, usize, f64, u32)> = HashMap::default();
    for (key, mut entries) in by_pair {
        let directed = |i: usize| {
            format!(
                "{}|{}",
                edges[i].start.as_deref().unwrap_or(""),
                edges[i].end.as_deref().unwrap_or("")
            )
        };
        entries.sort_by(|&a, &b| {
            compare_code_units(&directed(a), &directed(b))
                .then_with(|| compare_code_units(&edges[a].id, &edges[b].id))
        });
        let pair = pairs.intern(key);
        let len = entries.len();
        for (index, &e) in entries.iter().enumerate() {
            lanes.insert(
                edges[e].id.as_str(),
                (
                    index as f64,
                    len,
                    (index as f64 - (len as f64 - 1.0) / 2.0) * LANE_SEPARATION_PX,
                    pair,
                ),
            );
        }
    }

    let mut plans = Vec::with_capacity(edges.len());
    for (i, edge) in edges.iter().enumerate() {
        let lookup = |id: &Option<String>| {
            id.as_deref()
                .filter(|s| !s.is_empty())
                .and_then(|s| ctx.by_id.get(s).copied())
        };
        let (Some(source), Some(target)) = (lookup(&edge.start), lookup(&edge.end)) else {
            return Err(RouteErr::grid(
                GridErrorCode::MissingEndpoint,
                &format!("Missing endpoint for edge \"{}\"", edge.id),
            ));
        };
        let lca = common_container(ctx, source, target);
        let lane = match lanes.get(edge.id.as_str()) {
            Some(&l) => l,
            None => (
                0.0,
                1,
                0.0,
                pairs.intern(endpoint_pair_key(
                    edge.start.as_deref().unwrap_or(""),
                    edge.end.as_deref().unwrap_or(""),
                )),
            ),
        };
        plans.push(Plan {
            edge: i,
            start: source,
            end: target,
            lca,
            source: build_endpoint_plan(ctx, source, target, lca)?,
            target: build_endpoint_plan(ctx, target, source, lca)?,
            lane_index: lane.0,
            lane_offset: lane.2,
            bundle_size: lane.1,
            pair: lane.3,
        });
    }
    let ids: Vec<&str> = edges.iter().map(|e| e.id.as_str()).collect();
    resolve_ambiguous_sides(ctx, &mut plans, &ids);
    Ok(plans)
}

/// `assignCompactPortalCoordinates`.
pub(crate) fn assign_compact_portal_coordinates(desired: &[f64], low: f64, high: f64) -> Vec<f64> {
    let mut coordinates: Vec<f64> = Vec::with_capacity(desired.len());
    for (index, &c) in desired.iter().enumerate() {
        coordinates.push(if index == 0 {
            c
        } else {
            js_max(c, coordinates[index - 1] + MIN_PORT_SEPARATION_PX)
        });
    }
    for index in (0..coordinates.len()).rev() {
        let bound = if index == coordinates.len() - 1 {
            high
        } else {
            coordinates[index + 1] - MIN_PORT_SEPARATION_PX
        };
        coordinates[index] = js_min(coordinates[index], bound);
    }
    let mut sum = 0.0;
    for &c in desired {
        sum += c;
    }
    let average_desired = sum / desired.len() as f64;
    let mut sum = 0.0;
    for &c in &coordinates {
        sum += c;
    }
    let average_assigned = sum / coordinates.len() as f64;
    let minimum_shift = low - coordinates[0];
    let maximum_shift = high - coordinates[coordinates.len() - 1];
    let shift = clamp(
        average_desired - average_assigned,
        minimum_shift,
        maximum_shift,
    );
    coordinates.into_iter().map(|c| c + shift).collect()
}

#[derive(Clone, Copy)]
struct Demand {
    key: DemandKey,
    owner: usize,
    side: GridSide,
    plan: usize,
    opposite_coord: f64,
    preferred_coord: f64,
    compact_portal: bool,
    inner: Option<(DemandKey, GridSide)>,
}

fn assign_demand_coordinates(
    ctx: &Ctx,
    plans: &[Plan],
    ordered: &[usize],
    incident: &HashMap<usize, usize>,
    edge_ids: &[&str],
) -> HashMap<DemandKey, f64> {
    let mut demand_by_key: HashMap<DemandKey, usize> = HashMap::default();
    let mut demands_list: Vec<Demand> = Vec::new();
    for &pi in ordered {
        let plan = &plans[pi];
        if plan.is_self_loop() {
            continue;
        }
        for role in [ROLE_SOURCE, ROLE_TARGET] {
            let chain = &plan.endpoint(role).chain;
            for (index, e) in chain.iter().enumerate() {
                let key = plan.key(role, index);
                if demand_by_key.contains_key(&key) {
                    continue;
                }
                demand_by_key.insert(key, demands_list.len());
                demands_list.push(Demand {
                    key,
                    owner: e.owner,
                    side: e.side,
                    plan: pi,
                    opposite_coord: e.opposite_coord,
                    preferred_coord: e.preferred_coord,
                    compact_portal: e.compact_portal,
                    inner: (index > 0).then(|| (plan.key(role, index - 1), chain[index - 1].side)),
                });
            }
        }
    }
    let mut groups: Vec<(usize, GridSide, Vec<usize>)> = Vec::new();
    let mut group_index: HashMap<(usize, GridSide), usize> = HashMap::default();
    for (di, d) in demands_list.iter().enumerate() {
        match group_index.get(&(d.owner, d.side)) {
            Some(&g) => groups[g].2.push(di),
            None => {
                group_index.insert((d.owner, d.side), groups.len());
                groups.push((d.owner, d.side, vec![di]));
            }
        }
    }
    let depth_of = |owner: usize| ctx.container_chain(owner).len() as f64;
    let all_compact =
        |g: &(usize, GridSide, Vec<usize>)| g.2.iter().all(|&d| demands_list[d].compact_portal);
    groups.sort_by(|a, b| {
        ord(or(
            (all_compact(a) as i32 - all_compact(b) as i32) as f64,
            || depth_of(b.0) - depth_of(a.0),
        ))
    });
    let mut assigned: HashMap<DemandKey, f64> = HashMap::default();
    for (owner, side, mut demands) in groups {
        let rect = ctx.rect(owner);
        let title = ctx.title(owner);
        let mut low = if side.is_vertical() {
            rect.top + ROUTE_CLEARANCE_PX
        } else {
            rect.left + ROUTE_CLEARANCE_PX
        };
        let high = if side.is_vertical() {
            rect.bottom - ROUTE_CLEARANCE_PX
        } else {
            rect.right - ROUTE_CLEARANCE_PX
        };
        if let (true, Some(t)) = (side.is_vertical(), title) {
            low = js_max(low, t.bottom + ROUTE_CLEARANCE_PX);
        }
        let span = js_max(0.0, high - low);
        demands.sort_by(|&a, &b| {
            let (da, db) = (&demands_list[a], &demands_list[b]);
            then_num(da.opposite_coord - db.opposite_coord, || {
                compare_code_units(edge_ids[plans[da.plan].edge], edge_ids[plans[db.plan].edge])
            })
        });
        let compact_hierarchy =
            ctx.is_group(owner) && demands.iter().all(|&d| demands_list[d].compact_portal);
        let first_pair = plans[demands_list[demands[0]].plan].pair;
        if !(compact_hierarchy && demands.len() == 1)
            && demands
                .iter()
                .all(|&d| plans[demands_list[d].plan].pair == first_pair)
            && demands.iter().all(|&d| {
                let plan = &plans[demands_list[d].plan];
                plan.bundle_size == demands.len()
                    && incident.get(&plan.start) == Some(&plan.bundle_size)
                    && incident.get(&plan.end) == Some(&plan.bundle_size)
            })
        {
            let center = (low + high) / 2.0;
            let coordinates: Vec<f64> = demands
                .iter()
                .map(|&d| center + plans[demands_list[d].plan].lane_offset)
                .collect();
            if coordinates.iter().all(|&c| c >= low && c <= high) {
                for (i, &d) in demands.iter().enumerate() {
                    assigned.insert(demands_list[d].key, coordinates[i]);
                }
                continue;
            }
        }
        if compact_hierarchy {
            let container = ctx.containers[owner].as_ref();
            let corridors: Option<&[f64]> = container.map(|c| {
                if side.is_vertical() {
                    c.horizontal_corridors.as_slice()
                } else {
                    c.vertical_corridors.as_slice()
                }
            });
            let inner_coordinate = |d: &Demand, assigned: &HashMap<DemandKey, f64>| -> f64 {
                let Some((ik, _)) = d.inner else {
                    return d.preferred_coord;
                };
                let Some(&ii) = demand_by_key.get(&ik) else {
                    return d.preferred_coord;
                };
                let inner = &demands_list[ii];
                let Some(&coordinate) = assigned.get(&inner.key) else {
                    return d.preferred_coord;
                };
                let mut point = side_midpoint(&ctx.rect(inner.owner), inner.side);
                if inner.side.is_vertical() {
                    point.y = coordinate;
                } else {
                    point.x = coordinate;
                }
                tangential(point, side)
            };
            let preferred_coordinate = |d: &Demand, assigned: &HashMap<DemandKey, f64>| -> f64 {
                let inner_coord = d.inner.and_then(|(k, _)| assigned.get(&k).copied());
                let aligned = match (d.inner, inner_coord) {
                    (Some((_, s)), Some(_)) => s.is_vertical() == side.is_vertical(),
                    _ => false,
                };
                let clamped = clamp(
                    if aligned {
                        inner_coord.unwrap()
                    } else {
                        d.preferred_coord
                    },
                    low,
                    high,
                );
                let nearest = corridors.and_then(|cs| {
                    let mut best = *cs.first()?;
                    for &c in cs {
                        if (c - clamped).abs() < (best - clamped).abs() {
                            best = c;
                        }
                    }
                    Some(best)
                });
                match nearest {
                    Some(n) if (n - clamped).abs() <= PIXEL_EPSILON => n,
                    _ => clamped,
                }
            };
            if demands.len() == 1 {
                let d = &demands_list[demands[0]];
                let c = preferred_coordinate(d, &assigned);
                assigned.insert(d.key, c);
                continue;
            }
            if span >= MIN_PORT_SEPARATION_PX * (demands.len() as f64 - 1.0) {
                let mut order: Vec<(usize, f64)> = demands
                    .iter()
                    .map(|&d| (d, inner_coordinate(&demands_list[d], &assigned)))
                    .collect();
                order.sort_by(|a, b| {
                    let (da, db) = (&demands_list[a.0], &demands_list[b.0]);
                    then_num(
                        or(a.1 - b.1, || da.opposite_coord - db.opposite_coord),
                        || {
                            compare_code_units(
                                edge_ids[plans[da.plan].edge],
                                edge_ids[plans[db.plan].edge],
                            )
                        },
                    )
                });
                let desired: Vec<f64> = order
                    .iter()
                    .map(|&(d, _)| preferred_coordinate(&demands_list[d], &assigned))
                    .collect();
                let coordinates = assign_compact_portal_coordinates(&desired, low, high);
                for (i, &(d, _)) in order.iter().enumerate() {
                    assigned.insert(demands_list[d].key, coordinates[i]);
                }
                continue;
            }
        }
        if demands.len() == 1 || span <= 0.0 {
            assigned.insert(demands_list[demands[0]].key, (low + high) / 2.0);
            continue;
        }
        let step = span / (demands.len() as f64 - 1.0);
        for (index, &d) in demands.iter().enumerate() {
            assigned.insert(demands_list[d].key, low + step * index as f64);
        }
    }

    for &pi in ordered {
        let plan = &plans[pi];
        if plan.bundle_size != 1 {
            continue;
        }
        let (Some(sf), Some(tf)) = (plan.source.chain.last(), plan.target.chain.last()) else {
            continue;
        };
        if sf.side.is_vertical() != tf.side.is_vertical() {
            continue;
        }
        let sk = plan.key(ROLE_SOURCE, plan.source.chain.len() - 1);
        let tk = plan.key(ROLE_TARGET, plan.target.chain.len() - 1);
        let (Some(&sc), Some(&tc)) = (assigned.get(&sk), assigned.get(&tk)) else {
            continue;
        };
        if (sc - tc).abs() > PIXEL_EPSILON {
            continue;
        }
        let mut keys: Vec<(DemandKey, usize, GridSide)> = Vec::new();
        for role in [ROLE_SOURCE, ROLE_TARGET] {
            for (i, e) in plan.endpoint(role).chain.iter().enumerate() {
                keys.push((plan.key(role, i), e.owner, e.side));
            }
        }
        if keys
            .iter()
            .any(|k| k.2.is_vertical() != sf.side.is_vertical())
        {
            continue;
        }
        let aligned = [sc, tc].into_iter().find(|&c| {
            keys.iter()
                .all(|&(_, owner, side)| match side_interval(ctx, owner, side) {
                    Some((lo, hi)) => c >= lo - PIXEL_EPSILON && c <= hi + PIXEL_EPSILON,
                    None => false,
                })
        });
        if let Some(c) = aligned {
            for (k, _, _) in keys {
                assigned.insert(k, c);
            }
        }
    }
    assigned
}

/// `EndpointDemandEntry`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct EDemand {
    plan: usize,
    role: u8,
    opposite: usize,
}

struct EdgeStrings<'a> {
    ids: Vec<&'a str>,
    pair_keys: Vec<String>,
    directed: Vec<String>,
}

fn compare_endpoint_identity(
    s: &EdgeStrings,
    plans: &[Plan],
    a: &EDemand,
    b: &EDemand,
) -> std::cmp::Ordering {
    let (ea, eb) = (plans[a.plan].edge, plans[b.plan].edge);
    compare_code_units(&s.pair_keys[ea], &s.pair_keys[eb])
        .then_with(|| compare_code_units(&s.directed[ea], &s.directed[eb]))
        .then_with(|| compare_code_units(s.ids[ea], s.ids[eb]))
        .then(a.role.cmp(&b.role))
}

fn compare_endpoint_demands(
    ctx: &Ctx,
    s: &EdgeStrings,
    plans: &[Plan],
    a: &EDemand,
    b: &EDemand,
    side: GridSide,
) -> std::cmp::Ordering {
    let ra = ctx.rect(a.opposite);
    let rb = ctx.rect(b.opposite);
    let d = if side.is_vertical() {
        ra.cy - rb.cy
    } else {
        ra.cx - rb.cx
    };
    if d != 0.0 && !d.is_nan() {
        return ord(d);
    }
    compare_endpoint_identity(s, plans, a, b)
}

fn preferred_endpoint_coordinates(
    ctx: &Ctx,
    s: &EdgeStrings,
    plans: &[Plan],
    owner: usize,
    side: GridSide,
    demands: &[EDemand],
) -> Vec<(EDemand, f64)> {
    let Some((low, high)) = side_interval(ctx, owner, side) else {
        return Vec::new();
    };
    if demands.is_empty() {
        return Vec::new();
    }
    let mut sorted = demands.to_vec();
    sorted.sort_by(|a, b| compare_endpoint_demands(ctx, s, plans, a, b, side));
    if sorted.len() == 1 {
        let rect = ctx.rect(owner);
        let center = if side.is_vertical() { rect.cy } else { rect.cx };
        return vec![(sorted[0], clamp(center, low, high))];
    }
    let n1 = (sorted.len() - 1) as f64;
    if (high - low) / n1 < MIN_PORT_SEPARATION_PX {
        return sorted
            .iter()
            .enumerate()
            .map(|(i, &d)| (d, low + (i as f64 * (high - low)) / n1))
            .collect();
    }
    let desired: Vec<f64> = sorted
        .iter()
        .map(|d| {
            let r = ctx.rect(d.opposite);
            clamp(if side.is_vertical() { r.cy } else { r.cx }, low, high)
        })
        .collect();
    let coordinates = assign_compact_portal_coordinates(&desired, low, high);
    sorted.into_iter().zip(coordinates).collect()
}

fn lookup(list: &[(EDemand, f64)], d: &EDemand) -> Option<f64> {
    list.iter().rev().find(|(k, _)| k == d).map(|(_, c)| *c)
}

fn side_capacity(ctx: &Ctx, owner: usize, side: GridSide) -> usize {
    match side_interval(ctx, owner, side) {
        Some((low, high)) => 1 + ((high - low) / MIN_PORT_SEPARATION_PX).floor() as usize,
        None => 0,
    }
}

fn side_preferences(ctx: &Ctx, owner: usize, d: &EDemand) -> Vec<GridSide> {
    let opp = ctx.rect(d.opposite);
    let preferred = preferred_side(ctx, owner, Point::new(opp.cx, opp.cy));
    let rect = ctx.rect(owner);
    let mut sides: Vec<GridSide> = SIDES
        .into_iter()
        .filter(|&s| side_capacity(ctx, owner, s) > 0)
        .collect();
    sides.sort_by(|&a, &b| {
        if a == preferred {
            return std::cmp::Ordering::Less;
        }
        if b == preferred {
            return std::cmp::Ordering::Greater;
        }
        let pa = side_midpoint(&rect, a);
        let pb = side_midpoint(&rect, b);
        let da = (pa.x - opp.cx).abs() + (pa.y - opp.cy).abs();
        let db = (pb.x - opp.cx).abs() + (pb.y - opp.cy).abs();
        ord(or(da - db, || side_order(a) as f64 - side_order(b) as f64))
    });
    sides
}

fn is_axis_aligned(ctx: &Ctx, owner: usize, d: &EDemand) -> bool {
    let o = ctx.rect(owner);
    let p = ctx.rect(d.opposite);
    (o.cx - p.cx).abs() <= PIXEL_EPSILON || (o.cy - p.cy).abs() <= PIXEL_EPSILON
}

fn place_ports_beside_fixed(
    ctx: &Ctx,
    owner: usize,
    side: GridSide,
    fixed: &[f64],
    d: &EDemand,
) -> Option<f64> {
    let (low, high) = side_interval(ctx, owner, side)?;
    let opp = ctx.rect(d.opposite);
    let desired = clamp(if side.is_vertical() { opp.cy } else { opp.cx }, low, high);
    let mut candidates = vec![desired, low, high];
    for &c in fixed {
        candidates.push(c - EDGE_CLEARANCE_PX);
        candidates.push(c + EDGE_CLEARANCE_PX);
    }
    candidates.retain(|&c| {
        c >= low - PIXEL_EPSILON
            && c <= high + PIXEL_EPSILON
            && fixed
                .iter()
                .all(|&o| (c - o).abs() >= EDGE_CLEARANCE_PX - PIXEL_EPSILON)
    });
    candidates.sort_by(|&a, &b| ord(or((a - desired).abs() - (b - desired).abs(), || a - b)));
    candidates.first().copied()
}

fn allocate_endpoint_slots(
    ctx: &Ctx,
    s: &EdgeStrings,
    plans: &[Plan],
    owner: usize,
    demands: &[EDemand],
) -> HashMap<(usize, u8), (GridSide, f64)> {
    let mut assigned_by_side: Vec<(GridSide, Vec<EDemand>)> = Vec::new();
    let capacity = |side| side_capacity(ctx, owner, side);
    let mut ordered = demands.to_vec();
    ordered.sort_by(|a, b| compare_endpoint_identity(s, plans, a, b));
    let mut reserved: Vec<GridSide> = Vec::new();
    let mut aligned_coordinates: Vec<(GridSide, Vec<f64>)> = Vec::new();
    let mut shared: Vec<(GridSide, Vec<(EDemand, f64)>)> = Vec::new();
    fn count(abs: &[(GridSide, Vec<EDemand>)], side: GridSide) -> usize {
        abs.iter().find(|e| e.0 == side).map_or(0, |e| e.1.len())
    }
    fn record(abs: &mut Vec<(GridSide, Vec<EDemand>)>, d: EDemand, side: GridSide) {
        match abs.iter_mut().find(|e| e.0 == side) {
            Some(e) => e.1.push(d),
            None => abs.push((side, vec![d])),
        }
    }
    for d in ordered.iter().filter(|d| is_axis_aligned(ctx, owner, d)) {
        if let Some(side) = side_preferences(ctx, owner, d)
            .into_iter()
            .find(|&side| count(&assigned_by_side, side) < capacity(side))
        {
            record(&mut assigned_by_side, *d, side);
            if !reserved.contains(&side) {
                reserved.push(side);
            }
        }
    }
    for (side, assigned) in &assigned_by_side {
        let coords = preferred_endpoint_coordinates(ctx, s, plans, owner, *side, assigned);
        aligned_coordinates.push((*side, coords.into_iter().map(|(_, c)| c).collect()));
    }
    for d in ordered.iter().filter(|d| !is_axis_aligned(ctx, owner, d)) {
        let preferences: Vec<GridSide> = side_preferences(ctx, owner, d)
            .into_iter()
            .filter(|&side| count(&assigned_by_side, side) < capacity(side))
            .collect();
        let unreserved = preferences.iter().position(|c| !reserved.contains(c));
        let mut shared_ok = false;
        for (ci, &candidate) in preferences.iter().enumerate() {
            if !(unreserved.is_none() || ci < unreserved.unwrap()) || !reserved.contains(&candidate)
            {
                continue;
            }
            // tryShareReservedSide
            let mut fixed: Vec<f64> = aligned_coordinates
                .iter()
                .find(|e| e.0 == candidate)
                .map_or_else(Vec::new, |e| e.1.clone());
            if let Some(e) = shared.iter().find(|e| e.0 == candidate) {
                fixed.extend(e.1.iter().map(|(_, c)| *c));
            }
            if let Some(c) = place_ports_beside_fixed(ctx, owner, candidate, &fixed, d) {
                match shared.iter_mut().find(|e| e.0 == candidate) {
                    Some(e) => e.1.push((*d, c)),
                    None => shared.push((candidate, vec![(*d, c)])),
                }
                record(&mut assigned_by_side, *d, candidate);
                shared_ok = true;
                break;
            }
        }
        if shared_ok {
            continue;
        }
        let side = unreserved
            .map(|i| preferences[i])
            .or_else(|| preferences.first().copied());
        if let Some(side) = side {
            record(&mut assigned_by_side, *d, side);
        }
    }
    let mut assignments = HashMap::default();
    for (side, assigned) in &assigned_by_side {
        let Some((low, high)) = side_interval(ctx, owner, *side) else {
            continue;
        };
        let shared_side = shared.iter().find(|e| e.0 == *side).map(|e| &e.1);
        let fixed: Vec<EDemand> = match shared_side {
            Some(sh) => assigned
                .iter()
                .filter(|d| !sh.iter().any(|(k, _)| k == *d))
                .copied()
                .collect(),
            None => assigned.clone(),
        };
        let mut preferred = preferred_endpoint_coordinates(ctx, s, plans, owner, *side, &fixed);
        if let Some(sh) = shared_side {
            preferred.extend(sh.iter().copied());
        }
        let mut sorted = assigned.clone();
        sorted.sort_by(|a, b| compare_endpoint_demands(ctx, s, plans, a, b, *side));
        let len = sorted.len();
        for (index, d) in sorted.iter().enumerate() {
            let coordinate = lookup(&preferred, d).unwrap_or_else(|| {
                if len == 1 {
                    (low + high) / 2.0
                } else {
                    low + (index as f64 * (high - low)) / (len as f64 - 1.0)
                }
            });
            assignments.insert((d.plan, d.role), (*side, coordinate));
        }
    }
    assignments
}

#[allow(clippy::too_many_arguments)]
fn endpoint_candidates(
    ctx: &Ctx,
    plan_index: usize,
    plan: &Plan,
    role: u8,
    owner_demands: &[EDemand],
    owner_coordinates: &mut HashMap<(usize, GridSide), Vec<(EDemand, f64)>>,
    s: &EdgeStrings,
    plans: &[Plan],
    assignment: Option<(GridSide, f64)>,
    coordinated_owner: bool,
) -> Vec<EndpointCandidate> {
    let owner = if role == ROLE_SOURCE {
        plan.start
    } else {
        plan.end
    };
    let opposite = if role == ROLE_SOURCE {
        plan.end
    } else {
        plan.start
    };
    let opp = ctx.rect(opposite);
    let rect = ctx.rect(owner);
    let mut candidates: Vec<EndpointCandidate> = Vec::new();
    let mut keys: Vec<(GridSide, (u64, u64))> = Vec::new();
    let track = coordinated_owner && assignment.is_some();
    let mut add = |side: GridSide, coordinate: f64, rank: f64| {
        let Some((low, high)) = side_interval(ctx, owner, side) else {
            return;
        };
        if coordinate < low || coordinate > high {
            return;
        }
        let port = port_on(&rect, side, coordinate);
        let key = (side, point_key(port));
        if keys.contains(&key) {
            return;
        }
        keys.push(key);
        candidates.push(EndpointCandidate {
            side,
            port,
            connect: approach(port, side),
            rank,
            on_assigned_side: track.then(|| side == assignment.unwrap().0),
        });
    };
    if let (Some((side, coordinate)), 1) = (assignment, plan.bundle_size) {
        add(side, coordinate, -2.0);
    }
    if plan.bundle_size > 1 {
        let side = preferred_side(ctx, owner, Point::new(opp.cx, opp.cy));
        let center = if side.is_vertical() { rect.cy } else { rect.cx };
        add(side, center + plan.lane_offset, -1.0);
    }
    let me = EDemand {
        plan: plan_index,
        role,
        opposite,
    };
    for side in SIDES {
        if side_interval(ctx, owner, side).is_none() {
            continue;
        }
        let coords = owner_coordinates.entry((owner, side)).or_insert_with(|| {
            preferred_endpoint_coordinates(ctx, s, plans, owner, side, owner_demands)
        });
        let Some(coordinate) = lookup(coords, &me) else {
            continue;
        };
        let port = port_on(&rect, side, coordinate);
        let distance = (port.x - opp.cx).abs() + (port.y - opp.cy).abs();
        add(side, coordinate, distance);
    }
    candidates.sort_by(|a, b| {
        ord(or(a.rank - b.rank, || {
            side_order(a.side) as f64 - side_order(b.side) as f64
        }))
    });
    for (i, c) in candidates.iter_mut().enumerate() {
        c.rank = i as f64;
    }
    candidates
}

/// The port on `side` of `rect` at `coordinate`.
pub(crate) fn port_on(rect: &Rect, side: GridSide, coordinate: f64) -> Point {
    match side {
        GridSide::Left => Point::new(rect.left, coordinate),
        GridSide::Right => Point::new(rect.right, coordinate),
        GridSide::Top => Point::new(coordinate, rect.top),
        GridSide::Bottom => Point::new(coordinate, rect.bottom),
    }
}

/// The connect point `TERMINAL_APPROACH_PX` outside a port.
pub(crate) fn approach(port: Point, side: GridSide) -> Point {
    Point::new(
        port.x
            + match side {
                GridSide::Left => -TERMINAL_APPROACH_PX,
                GridSide::Right => TERMINAL_APPROACH_PX,
                _ => 0.0,
            },
        port.y
            + match side {
                GridSide::Top => -TERMINAL_APPROACH_PX,
                GridSide::Bottom => TERMINAL_APPROACH_PX,
                _ => 0.0,
            },
    )
}

/// `prepareEdgeRoutes`.
pub(crate) fn prepare_edge_routes(
    ctx: &Ctx,
    edges: &[super::types::GridEdge],
    pairs: &mut Interner,
) -> Result<Prepared, RouteErr> {
    let plans = collect_route_plans(ctx, edges, pairs)?;
    let strings = EdgeStrings {
        ids: edges.iter().map(|e| e.id.as_str()).collect(),
        pair_keys: edges
            .iter()
            .map(|e| {
                endpoint_pair_key(
                    e.start.as_deref().unwrap_or(""),
                    e.end.as_deref().unwrap_or(""),
                )
            })
            .collect(),
        directed: edges
            .iter()
            .map(|e| {
                format!(
                    "{}|{}",
                    e.start.as_deref().unwrap_or(""),
                    e.end.as_deref().unwrap_or("")
                )
            })
            .collect(),
    };
    let mut pair_counts: HashMap<&str, usize> = HashMap::default();
    let mut incident: HashMap<usize, usize> = HashMap::default();
    for plan in &plans {
        *pair_counts
            .entry(strings.pair_keys[plan.edge].as_str())
            .or_insert(0) += 1;
        *incident.entry(plan.start).or_insert(0) += 1;
        if plan.end != plan.start {
            *incident.entry(plan.end).or_insert(0) += 1;
        }
    }
    let eligible: Vec<bool> = plans
        .iter()
        .map(|p| {
            !p.is_self_loop()
                && p.source.chain.len() == 1
                && p.target.chain.len() == 1
                && !p.source.boundary
                && !p.target.boundary
        })
        .collect();
    let mut demands_by_owner: Vec<(usize, Vec<EDemand>)> = Vec::new();
    let mut owner_index: HashMap<usize, usize> = HashMap::default();
    let mut push = |owner: usize, d: EDemand| match owner_index.get(&owner) {
        Some(&i) => demands_by_owner[i].1.push(d),
        None => {
            owner_index.insert(owner, demands_by_owner.len());
            demands_by_owner.push((owner, vec![d]));
        }
    };
    for (pi, plan) in plans.iter().enumerate() {
        if !eligible[pi] {
            continue;
        }
        push(
            plan.start,
            EDemand {
                plan: pi,
                role: ROLE_SOURCE,
                opposite: plan.end,
            },
        );
        push(
            plan.end,
            EDemand {
                plan: pi,
                role: ROLE_TARGET,
                opposite: plan.start,
            },
        );
    }
    let mut assignments: HashMap<(usize, u8), (GridSide, f64)> = HashMap::default();
    let mut coordinated_owner = vec![false; ctx.nodes.len()];
    let mut coordinated = vec![false; plans.len()];
    for (owner, demands) in &demands_by_owner {
        assignments.extend(allocate_endpoint_slots(
            ctx, &strings, &plans, *owner, demands,
        ));
        let has_aligned = demands.iter().any(|d| is_axis_aligned(ctx, *owner, d));
        let has_unaligned = demands.iter().any(|d| !is_axis_aligned(ctx, *owner, d));
        if has_aligned && has_unaligned {
            coordinated_owner[*owner] = true;
            for d in demands {
                if !is_axis_aligned(ctx, *owner, d) {
                    coordinated[d.plan] = true;
                }
            }
        }
    }
    let mut owner_coordinates = HashMap::default();
    let mut candidates: Vec<Option<(Vec<EndpointCandidate>, Vec<EndpointCandidate>)>> =
        Vec::with_capacity(plans.len());
    for (pi, plan) in plans.iter().enumerate() {
        if !eligible[pi] {
            candidates.push(None);
            continue;
        }
        let mut one = |role: u8| {
            let owner = if role == ROLE_SOURCE {
                plan.start
            } else {
                plan.end
            };
            let demands = owner_index
                .get(&owner)
                .map_or(&[][..], |&i| &demands_by_owner[i].1[..]);
            endpoint_candidates(
                ctx,
                pi,
                plan,
                role,
                demands,
                &mut owner_coordinates,
                &strings,
                &plans,
                assignments.get(&(pi, role)).copied(),
                coordinated_owner[owner],
            )
        };
        let sources = one(ROLE_SOURCE);
        let targets = one(ROLE_TARGET);
        candidates.push(Some((sources, targets)));
    }
    let products: Vec<f64> = candidates
        .iter()
        .map(|c| c.as_ref().map_or(0.0, |(s, t)| (s.len() * t.len()) as f64))
        .collect();
    let route_class = |plan: &Plan| -> f64 {
        if plan.is_self_loop() {
            return 0.0;
        }
        let (s, t) = (plan.start, plan.end);
        if (ctx.is_group(s) && ctx.is_ancestor_group(s, t))
            || (ctx.is_group(t) && ctx.is_ancestor_group(t, s))
        {
            return 1.0;
        }
        if ctx.info[s].parent != ctx.info[t].parent {
            return 2.0;
        }
        if pair_counts[strings.pair_keys[plan.edge].as_str()] > 1 {
            3.0
        } else {
            4.0
        }
    };
    let classes: Vec<f64> = plans.iter().map(route_class).collect();
    let mut ordered: Vec<usize> = (0..plans.len()).collect();
    ordered.sort_by(|&a, &b| {
        let (pa, pb) = (&plans[a], &plans[b]);
        let ba = (pa.source.chain.len() + pa.target.chain.len()) as f64 - 2.0;
        let bb = (pb.source.chain.len() + pb.target.chain.len()) as f64 - 2.0;
        let d = or(classes[a] - classes[b], || {
            or(bb - ba, || products[a] - products[b])
        });
        ord(d)
            .then_with(|| {
                compare_code_units(&strings.pair_keys[pa.edge], &strings.pair_keys[pb.edge])
            })
            .then_with(|| {
                compare_code_units(&strings.directed[pa.edge], &strings.directed[pb.edge])
            })
            .then_with(|| compare_code_units(strings.ids[pa.edge], strings.ids[pb.edge]))
    });
    let demand_coords = assign_demand_coordinates(ctx, &plans, &ordered, &incident, &strings.ids);
    Ok(Prepared {
        plans,
        eligible,
        ordered,
        demand_coords,
        candidates,
        incident,
        coordinated,
    })
}
