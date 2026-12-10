//! `routerSession.ts` and `routerSparse.ts`: the routing transaction, its
//! bundle retries, and the sparse visibility routes.

use super::compat::*;
use super::constraint::*;
use super::ctx::{Cid, ContainerInfo, Ctx};
use super::geom::*;
use super::occupancy::RouteOccupancyIndex;
use super::planning::*;
use super::search::*;
use super::topology::*;
use super::types::*;
use super::{GridRouteInput, RouteErr};
use crate::grid::hash::HashMap;

/// `legacyRoute`: the corridor route of a segment.
#[derive(Clone, Copy)]
struct Legacy {
    container: Cid,
    start: Attachment,
    end: Attachment,
    lane: f64,
}

impl Legacy {
    fn route(&self, ctx: &Ctx, root: &ContainerInfo) -> Result<Vec<Point>, RouteErr> {
        route_within_container(ctx, root, self.container, &self.start, &self.end, self.lane)
    }
}

/// A `SegmentAttachmentAlternative`: the attachment and, for a portal, what
/// selecting it commits.
#[derive(Clone, Copy)]
struct Alt {
    attachment: Attachment,
    select: Option<(DemandKey, PairedPortal, f64)>,
}

fn route_not_found(message: String) -> RouteErr {
    RouteErr::grid(GridErrorCode::RouteNotFound, &message)
}

fn invalid_fallback(edge_id: &str) -> RouteErr {
    route_not_found(format!("Invalid legacy fallback for \"{edge_id}\""))
}

/// `TERMINAL_APPROACH_PX`-free search orientation of a side: `H` (1) for
/// left/right, `V` (2) otherwise.
fn search_orientation(side: GridSide) -> u8 {
    if side.is_vertical() {
        1
    } else {
        2
    }
}

/// Lists a segment's start (`true`) or end alternatives.
type AltFn<'f> = dyn Fn(&mut Session, bool) -> Result<Vec<Alt>, RouteErr> + 'f;

/// The routing state of one invocation (`GridEdgeRoutingSession`).
struct Session<'a> {
    ctx: &'a Ctx<'a>,
    root: &'a ContainerInfo,
    edges: &'a [GridEdge],
    prepared: Prepared,
    modes: RoutingModes,
    rc: RoutingContext,
    ws: Workspace,
    memo: ArcMemo,
    overlays: Vec<Option<Overlay>>,
    portals: HashMap<DemandKey, PairedPortal>,
    owner_side_counts: HashMap<(usize, GridSide), usize>,
    self_loop_counts: HashMap<(usize, GridSide), usize>,
    pair_routes: HashMap<u32, Vec<Vec<Point>>>,
    points: Vec<Option<Vec<Point>>>,
}

pub(super) fn route(input: GridRouteInput) -> Result<Vec<Vec<Point>>, RouteErr> {
    let ctx = Ctx::new(
        input.nodes,
        input.containers,
        input.items,
        input.self_loop_labels,
    );
    let root = root_container_meta(&ctx);
    let mut pairs = Interner::default();
    let prepared = prepare_edge_routes(&ctx, input.edges, &mut pairs)?;
    let modes = prepare_routing_modes(&ctx, &root, &prepared)?;
    let rc = build_routing_context(&ctx, &root, &modes.routed_containers)?;
    let overlays = rc
        .topologies
        .iter()
        .map(|t| t.as_ref().map(|_| Overlay::default()))
        .collect();
    let mut owner_side_counts = HashMap::default();
    let mut counted: crate::grid::hash::HashSet<DemandKey> = Default::default();
    for &pi in &prepared.ordered {
        let plan = &prepared.plans[pi];
        if plan.is_self_loop() {
            continue;
        }
        for role in [ROLE_SOURCE, ROLE_TARGET] {
            for (i, e) in plan.endpoint(role).chain.iter().enumerate() {
                if counted.insert(plan.key(role, i)) {
                    *owner_side_counts.entry((e.owner, e.side)).or_insert(0) += 1;
                }
            }
        }
    }
    let mut session = Session {
        ctx: &ctx,
        root: &root,
        edges: input.edges,
        points: vec![None; input.edges.len()],
        prepared,
        modes,
        rc,
        ws: Workspace::default(),
        memo: ArcMemo::default(),
        overlays,
        portals: HashMap::default(),
        owner_side_counts,
        self_loop_counts: HashMap::default(),
        pair_routes: HashMap::default(),
    };
    let mut by_pair: Vec<(u32, Vec<usize>)> = Vec::new();
    let mut pair_index: HashMap<u32, usize> = HashMap::default();
    for &pi in &session.prepared.ordered {
        let pair = session.prepared.plans[pi].pair;
        match pair_index.get(&pair) {
            Some(&i) => by_pair[i].1.push(pi),
            None => {
                pair_index.insert(pair, by_pair.len());
                by_pair.push((pair, vec![pi]));
            }
        }
    }
    for (_, plans) in &by_pair {
        session.route_bundle(plans)?;
    }
    Ok(session
        .points
        .into_iter()
        .map(|p| p.unwrap_or_default())
        .collect())
}

/// `pairedPortal(entry)`.
fn paired_portal(
    ctx: &Ctx,
    portals: &mut HashMap<DemandKey, PairedPortal>,
    demand_coords: &HashMap<DemandKey, f64>,
    plan: &Plan,
    role: u8,
    index: usize,
) -> Result<PairedPortal, RouteErr> {
    let key = plan.key(role, index);
    if let Some(p) = portals.get(&key) {
        return Ok(*p);
    }
    let entry = &plan.endpoint(role).chain[index];
    let owner = entry.owner;
    if !ctx.is_group(owner) {
        return Err(route_not_found(format!(
            "Missing portal owner \"{}\"",
            ctx.nodes[owner].id
        )));
    }
    let rect = ctx.rect(owner).router();
    let coordinate = demand_coords
        .get(&key)
        .copied()
        .unwrap_or(if entry.side.is_vertical() {
            (rect.top + rect.bottom) / 2.0
        } else {
            (rect.left + rect.right) / 2.0
        });
    let Some(range) = portal_range(rect, ctx.title(owner), entry.side)? else {
        return Err(route_not_found(format!(
            "No legal {} portal for \"{}\"",
            entry.side.as_str(),
            ctx.nodes[owner].id
        )));
    };
    let portal = build_paired_portal(
        owner,
        &ctx.nodes[owner].id,
        rect,
        ctx.title(owner),
        entry.side,
        clamp(coordinate, range.low, range.high),
    )?;
    portals.insert(key, portal);
    Ok(portal)
}

/// `alternativePairedPortals(entry, interior)`.
fn alternative_paired_portals(
    ctx: &Ctx,
    portals: &mut HashMap<DemandKey, PairedPortal>,
    demand_coords: &HashMap<DemandKey, f64>,
    plan: &Plan,
    role: u8,
    index: usize,
    interior: bool,
) -> Result<Vec<Alt>, RouteErr> {
    let selected = paired_portal(ctx, portals, demand_coords, plan, role, index)?;
    let entry = &plan.endpoint(role).chain[index];
    let owner = entry.owner;
    if !ctx.is_group(owner) {
        return Ok(Vec::new());
    }
    let rect = ctx.rect(owner).router();
    let Some(range) = portal_range(rect, ctx.title(owner), entry.side)? else {
        return Ok(Vec::new());
    };
    let corridors: &[f64] = match ctx.containers[owner].as_ref() {
        Some(c) if entry.side.is_vertical() => &c.horizontal_corridors,
        Some(c) => &c.vertical_corridors,
        None => &[],
    };
    let key = plan.key(role, index);
    let mut out = Vec::new();
    for coordinate in bounded_alternative_portal_coordinates(
        selected.tangential_coordinate,
        range.low,
        range.high,
        corridors,
    ) {
        let portal = build_paired_portal(
            owner,
            &ctx.nodes[owner].id,
            rect,
            ctx.title(owner),
            entry.side,
            coordinate,
        )?;
        out.push(Alt {
            attachment: portal_attachment(&portal, interior),
            select: Some((key, portal, coordinate)),
        });
    }
    Ok(out)
}

fn item_segment_attachment(
    ctx: &Ctx,
    demand_coords: &HashMap<DemandKey, f64>,
    plan: &Plan,
    role: u8,
    index: usize,
    container: Cid,
) -> Result<Attachment, RouteErr> {
    let e = &plan.endpoint(role).chain[index];
    item_attachment(
        ctx,
        e.owner,
        e.side,
        Some(&plan.key(role, index)),
        container,
        demand_coords,
        None,
    )
}

/// `alternativeItemAttachments`.
fn alternative_item_attachments(
    ctx: &Ctx,
    demand_coords: &HashMap<DemandKey, f64>,
    plan: &Plan,
    role: u8,
    index: usize,
    container: Cid,
) -> Result<Vec<Alt>, RouteErr> {
    let current = item_segment_attachment(ctx, demand_coords, plan, role, index, container)?;
    let owner = plan.endpoint(role).chain[index].owner;
    let key = plan.key(role, index);
    let mut out = Vec::new();
    for side in [
        GridSide::Right,
        GridSide::Bottom,
        GridSide::Left,
        GridSide::Top,
    ] {
        if side == current.side || (side == GridSide::Top && ctx.title(owner).is_some()) {
            continue;
        }
        let Some((low, high)) = side_interval(ctx, owner, side) else {
            continue;
        };
        let rect = ctx.rect(owner);
        let center = if side.is_vertical() { rect.cy } else { rect.cx };
        let coordinate = js_max(low, js_min(high, center + plan.lane_offset));
        let attachment = item_attachment(
            ctx,
            owner,
            side,
            Some(&key),
            container,
            demand_coords,
            Some(coordinate),
        )?;
        out.push(Alt {
            attachment,
            select: None,
        });
    }
    out.truncate(3);
    Ok(out)
}

/// Builds the overlay and finds the endpoint vertices. Returns the vertex
/// ids (if present) and the live estimated bytes.
fn overlay_ids(
    topology: &Topology,
    overlay: &mut Overlay,
    base_bytes: f64,
    start: Point,
    end: Point,
    lanes: &[Point],
) -> Result<(Option<u32>, Option<u32>, f64), RouteErr> {
    overlay.build(topology, start, end, lanes)?;
    let live = base_bytes + overlay.estimated_bytes - topology.estimated_bytes;
    let graph = Graph {
        base: topology,
        ov: overlay,
    };
    Ok((graph.vertex_id(start), graph.vertex_id(end), live))
}

/// The search parts of a routing context and session.
struct Search<'s> {
    rc: &'s mut RoutingContext,
    ws: &'s mut Workspace,
    overlays: &'s mut [Option<Overlay>],
    memo: &'s mut ArcMemo,
}

/// `sparseSameContainerRoute`.
#[allow(clippy::too_many_arguments)]
fn sparse_same_container_route(
    ctx: &Ctx,
    root: &ContainerInfo,
    edge_id: &str,
    plan: &Plan,
    sources: &[EndpointCandidate],
    targets: &[EndpointCandidate],
    legacy: &Legacy,
    s: Search,
    pair_routes: &[Vec<Point>],
    occupied: &mut RouteOccupancyIndex,
    prioritize: bool,
) -> Result<Vec<Point>, RouteErr> {
    let lca = plan.lca;
    let legacy_valid = |route: &Vec<Point>| {
        validate_same_container_route(ctx, route, plan.start, plan.end, lca)
            && (plan.bundle_size <= 1 || route_satisfies_pair_constraints(route, pair_routes))
    };
    if s.rc.fallback[lca].is_some() {
        let route = legacy.route(ctx, root)?;
        return if legacy_valid(&route) {
            Ok(route)
        } else {
            Err(invalid_fallback(edge_id))
        };
    }
    let Search {
        rc,
        ws,
        overlays,
        memo,
    } = s;
    let (Some(topology), Some(overlay)) = (rc.topologies[lca].as_ref(), overlays[lca].as_mut())
    else {
        return Err(route_not_found(format!(
            "Missing routing topology \"{}\"",
            ctx.cid_str(lca)
        )));
    };
    if sources.is_empty() || targets.is_empty() {
        return Err(route_not_found(if plan.bundle_size > 1 {
            format!("No distinct lane route for \"{edge_id}\"")
        } else {
            format!("No legal endpoint candidates for \"{edge_id}\"")
        }));
    }
    struct Pair {
        s: EndpointCandidate,
        t: EndpointCandidate,
        rank: f64,
        lower: Cost,
    }
    let mut pairs: Vec<Pair> = Vec::with_capacity(sources.len() * targets.len());
    for sc in sources {
        for tc in targets {
            let rank = sc.rank * targets.len() as f64 + tc.rank;
            let (length, bends) = endpoint_pair_lower_bound(sc, tc);
            pairs.push(Pair {
                s: *sc,
                t: *tc,
                rank,
                lower: [length, bends, 0.0, rank],
            });
        }
    }
    pairs.sort_by(|a, b| {
        compare_cost(&a.lower, &b.lower)
            .cmp(&0)
            .then(side_order(a.s.side).cmp(&side_order(b.s.side)))
            .then(side_order(a.t.side).cmp(&side_order(b.t.side)))
    });
    let pair_segments = pair_route_segments(pair_routes);
    let base_bytes = rc.base_estimated_bytes;
    let mut best: Option<(Cost, Vec<Point>)> = None;
    let mut search_cap: Option<RouteErr> = None;
    // mode: 0 all, 1 preferred, 2 assigned-side
    let mut search_pairs = |avoid: bool,
                            mode: u8,
                            best: &mut Option<(Cost, Vec<Point>)>,
                            search_cap: &mut Option<RouteErr>,
                            occupied: &mut RouteOccupancyIndex|
     -> Result<(), RouteErr> {
        let use_arc = plan.bundle_size > 1 || avoid;
        memo.begin(topology.arc_count());
        for pair in &pairs {
            if mode == 1 && pair.rank != 0.0 {
                continue;
            }
            if mode == 2
                && (pair.s.on_assigned_side == Some(false)
                    || pair.t.on_assigned_side == Some(false))
            {
                continue;
            }
            if let Some((cost, _)) = best.as_ref() {
                if compare_cost(cost, &pair.lower) <= 0 {
                    break;
                }
            }
            let attempt = (|| -> Result<Option<(Cost, Vec<Point>)>, RouteErr> {
                assert_budget(rc.search_budget)?;
                let lanes = [Point::new(
                    (pair.s.connect.x + pair.t.connect.x) / 2.0,
                    (pair.s.connect.y + pair.t.connect.y) / 2.0,
                )];
                let lanes: &[Point] = if plan.bundle_size > 1
                    && (pair.s.connect.x == pair.t.connect.x
                        || pair.s.connect.y == pair.t.connect.y)
                {
                    &lanes
                } else {
                    &[]
                };
                let (sid, tid, live) = overlay_ids(
                    topology,
                    overlay,
                    base_bytes,
                    pair.s.connect,
                    pair.t.connect,
                    lanes,
                )?;
                if live > DEFAULT_MAX_ROUTING_ESTIMATED_BYTES {
                    return Err(RouteErr::Limit {
                        reason: super::LimitReason::EstimatedMemory,
                        invocation: false,
                    });
                }
                let (Some(sid), Some(tid)) = (sid, tid) else {
                    return Err(route_not_found(format!(
                        "Endpoint projection is missing from the routing overlay for \"{edge_id}\""
                    )));
                };
                let options = SearchOptions {
                    endpoint_rank: pair.rank,
                    initial_orientation: search_orientation(pair.s.side),
                    initial_side: None,
                    initial_length: TERMINAL_APPROACH_PX,
                    target_orientation: search_orientation(pair.t.side),
                    target_side: None,
                    target_length: TERMINAL_APPROACH_PX,
                    estimated_bytes_base: live,
                };
                let graph = Graph {
                    base: topology,
                    ov: overlay,
                };
                let mut allowed = |from: Point, to: Point| {
                    (plan.bundle_size <= 1 || pair_arc_allowed(from, to, &pair_segments))
                        && !(avoid && occupied.conflicts_with_arc(from, to, plan.pair))
                };
                let result = find_shortest_route(
                    &graph,
                    sid,
                    tid,
                    &options,
                    ws,
                    &mut rc.search_budget,
                    if use_arc { Some(&mut allowed) } else { None },
                    Some(&mut *memo),
                )?;
                let Some(result) = result else {
                    return Ok(None);
                };
                let mut raw = Vec::with_capacity(result.points.len() + 2);
                raw.push(pair.s.port);
                raw.extend_from_slice(&result.points);
                raw.push(pair.t.port);
                let points = normalize_polyline(&raw);
                if !validate_same_container_route(ctx, &points, plan.start, plan.end, lca) {
                    return Ok(None);
                }
                if plan.bundle_size > 1 && !route_satisfies_pair_constraints(&points, pair_routes) {
                    return Ok(None);
                }
                if avoid && occupied.conflicts_with_route(&points, plan.pair) {
                    return Ok(None);
                }
                Ok(Some((result.cost, points)))
            })();
            match attempt {
                Ok(Some((cost, points))) => {
                    if best
                        .as_ref()
                        .is_none_or(|(b, _)| compare_cost(&cost, b) < 0)
                    {
                        *best = Some((cost, points));
                        *search_cap = None;
                    }
                }
                Ok(None) => {}
                Err(e @ RouteErr::Limit { .. }) => {
                    if best.is_none() {
                        *search_cap = Some(e);
                    }
                    break;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    };
    let avoid = occupied.size() > 0;
    if prioritize {
        search_pairs(avoid, 1, &mut best, &mut search_cap, occupied)?;
        search_pairs(avoid, 2, &mut best, &mut search_cap, occupied)?;
    }
    if best.is_none() {
        search_pairs(avoid, 0, &mut best, &mut search_cap, occupied)?;
    }
    if best.is_none() && search_cap.is_none() && occupied.size() > 0 {
        search_pairs(false, 0, &mut best, &mut search_cap, occupied)?;
    }
    if search_cap.is_some() {
        let route = legacy.route(ctx, root)?;
        return if legacy_valid(&route) {
            Ok(route)
        } else {
            Err(invalid_fallback(edge_id))
        };
    }
    match best {
        Some((_, points)) => Ok(points),
        None => Err(route_not_found(if plan.bundle_size > 1 {
            format!("No distinct lane route for \"{edge_id}\"")
        } else {
            format!("No cell-aware route for \"{edge_id}\"")
        })),
    }
}

/// `selfLoopAttachments`: the start and target candidates.
fn self_loop_attachments(
    ctx: &Ctx,
    owner: usize,
    side: GridSide,
    index: usize,
) -> Option<(EndpointCandidate, EndpointCandidate)> {
    let (low, high) = side_interval(ctx, owner, side)?;
    if high - low < SELF_LOOP_PORT_GAP {
        return None;
    }
    let rect = ctx.rect(owner);
    let center = (low + high) / 2.0;
    let offset = index as f64 * SELF_LOOP_PORT_OFFSET_STEP;
    let c0 = center - SELF_LOOP_PORT_GAP / 2.0 - offset;
    let c1 = center + SELF_LOOP_PORT_GAP / 2.0 + offset;
    if c0 < low || c1 > high {
        return None;
    }
    let candidate = |c: f64| {
        let port = port_on(&rect, side, c);
        EndpointCandidate {
            side,
            port,
            connect: approach(port, side),
            rank: 0.0,
            on_assigned_side: None,
        }
    };
    Some((candidate(c0), candidate(c1)))
}

impl Session<'_> {
    fn edge_id(&self, plan: &Plan) -> &str {
        &self.edges[plan.edge].id
    }

    fn occupancy_for(&mut self, c: Cid) -> &mut RouteOccupancyIndex {
        self.modes.occupancy[c].get_or_insert_with(RouteOccupancyIndex::default)
    }

    /// `sparseSelfLoopRoute`.
    fn sparse_self_loop(
        &mut self,
        plan: &Plan,
        pair_routes: &[Vec<Point>],
    ) -> Result<(Vec<Point>, GridSide, usize), RouteErr> {
        let ctx = self.ctx;
        let owner = plan.start;
        let edge_id = &self.edges[plan.edge].id;
        let container = ctx.info[owner].parent;
        let label = ctx.self_loop_labels.get(edge_id.as_str()).copied();
        let legacy_valid = |points: &Vec<Point>| {
            validate_same_container_route(ctx, points, owner, owner, container)
                && route_satisfies_pair_constraints(points, pair_routes)
        };
        let legacy = |s: &Session| {
            route_obstacle_clear_self_loop(
                ctx,
                owner,
                &s.owner_side_counts,
                &s.self_loop_counts,
                label.as_ref(),
            )
        };
        if self.rc.fallback.get(container).copied().flatten().is_some() {
            let r = legacy(self)?;
            return if legacy_valid(&r.0) {
                Ok(r)
            } else {
                Err(invalid_fallback(edge_id))
            };
        }
        if self
            .rc
            .topologies
            .get(container)
            .is_none_or(|t| t.is_none())
            || self.overlays.get(container).is_none_or(|o| o.is_none())
        {
            return Err(route_not_found(format!(
                "Missing routing topology \"{}\"",
                ctx.cid_str(container)
            )));
        }
        let sides =
            ordered_self_loop_sides(ctx, owner, &self.owner_side_counts, &self.self_loop_counts);
        if let Some(req) = label.as_ref() {
            for &side in &sides {
                let index = self
                    .self_loop_counts
                    .get(&(owner, side))
                    .copied()
                    .unwrap_or(0);
                let rect = ctx.rect(owner);
                let demand = if side.is_vertical() { rect.cy } else { rect.cx };
                for points in
                    label_aware_self_loop_candidates(&rect, side, index as f64, demand, req)
                {
                    if validate_same_container_route(ctx, &points, owner, owner, container)
                        && route_satisfies_pair_constraints(&points, pair_routes)
                    {
                        return Ok((points, side, index));
                    }
                }
            }
        }
        let pair_segments = pair_route_segments(pair_routes);
        let arc_count = self.rc.topologies[container].as_ref().unwrap().arc_count();
        self.memo.begin(arc_count);
        for &side in &sides {
            let index = self
                .self_loop_counts
                .get(&(owner, side))
                .copied()
                .unwrap_or(0);
            let Some((start, target)) = self_loop_attachments(ctx, owner, side, index) else {
                continue;
            };
            let attempt = (|| -> Result<Option<Vec<Point>>, RouteErr> {
                let rc = &mut self.rc;
                assert_budget(rc.search_budget)?;
                let topology = rc.topologies[container].as_ref().unwrap();
                let overlay = self.overlays[container].as_mut().unwrap();
                let lanes = [Point::new(
                    (start.connect.x + target.connect.x) / 2.0,
                    (start.connect.y + target.connect.y) / 2.0,
                )];
                let (sid, tid, live) = overlay_ids(
                    topology,
                    overlay,
                    rc.base_estimated_bytes,
                    start.connect,
                    target.connect,
                    &lanes,
                )?;
                let (Some(sid), Some(tid)) = (sid, tid) else {
                    return Err(route_not_found(format!(
                        "Self-loop endpoint projection is missing from the routing overlay for \"{edge_id}\""
                    )));
                };
                let orientation = search_orientation(side);
                let options = SearchOptions {
                    endpoint_rank: 0.0,
                    initial_orientation: orientation,
                    initial_side: Some(side),
                    initial_length: TERMINAL_APPROACH_PX,
                    target_orientation: orientation,
                    target_side: Some(side),
                    target_length: TERMINAL_APPROACH_PX,
                    estimated_bytes_base: live,
                };
                let graph = Graph {
                    base: topology,
                    ov: overlay,
                };
                let mut allowed =
                    |from: Point, to: Point| pair_arc_allowed(from, to, &pair_segments);
                let Some(route) = find_shortest_route(
                    &graph,
                    sid,
                    tid,
                    &options,
                    &mut self.ws,
                    &mut rc.search_budget,
                    Some(&mut allowed),
                    Some(&mut self.memo),
                )?
                else {
                    return Ok(None);
                };
                let mut raw = Vec::with_capacity(route.points.len() + 2);
                raw.push(start.port);
                raw.extend_from_slice(&route.points);
                raw.push(target.port);
                let points = normalize_polyline(&raw);
                Ok(
                    (validate_same_container_route(ctx, &points, owner, owner, container)
                        && route_satisfies_pair_constraints(&points, pair_routes))
                    .then_some(points),
                )
            })();
            match attempt {
                Ok(Some(points)) => return Ok((points, side, index)),
                Ok(None) => {}
                Err(RouteErr::Limit { .. }) => {
                    let r = legacy(self)?;
                    return if legacy_valid(&r.0) {
                        Ok(r)
                    } else {
                        Err(invalid_fallback(edge_id))
                    };
                }
                Err(e) => return Err(e),
            }
        }
        Err(route_not_found(format!(
            "No distinct self-loop route for \"{edge_id}\""
        )))
    }

    /// `sparseContainerSegment`. `alternatives(is_start)` lists the start
    /// or end alternatives. Selected portal alternatives are committed
    /// before returning.
    #[allow(clippy::too_many_arguments)]
    fn sparse_container_segment(
        &mut self,
        edge_id: &str,
        container: Cid,
        start: Attachment,
        end: Attachment,
        legacy: Legacy,
        pair_routes: &[Vec<Point>],
        alternatives: &AltFn,
        allow_shared: bool,
        occupied: Option<Cid>,
        pair: u32,
    ) -> Result<Vec<Point>, RouteErr> {
        let ctx = self.ctx;
        let root = self.root;
        let legacy_valid = |route: &Vec<Point>| {
            validate_container_segment(ctx, route, Some(start.owner), Some(end.owner), container)
                && route_satisfies_pair_constraints(route, pair_routes)
        };
        let fallback = || -> Result<Vec<Point>, RouteErr> {
            let route = legacy.route(ctx, root)?;
            if legacy_valid(&route) {
                Ok(route)
            } else {
                Err(invalid_fallback(edge_id))
            }
        };
        if self.rc.fallback.get(container).copied().flatten().is_some() {
            return fallback();
        }
        if self
            .rc
            .topologies
            .get(container)
            .is_none_or(|t| t.is_none())
            || self.overlays.get(container).is_none_or(|o| o.is_none())
        {
            return Err(route_not_found(format!(
                "Missing routing topology \"{}\"",
                ctx.cid_str(container)
            )));
        }
        struct Attempt {
            start: Attachment,
            end: Attachment,
            select: Vec<(DemandKey, PairedPortal, f64)>,
        }
        let mut attempts = vec![Attempt {
            start,
            end,
            select: Vec::new(),
        }];
        let mut alternatives_added = false;
        let pair_segments = pair_route_segments(pair_routes);
        let passes: &[bool] = match occupied {
            Some(c) if self.modes.occupancy[c].as_ref().map_or(0, |o| o.size()) > 0 => {
                &[true, false]
            }
            _ => &[false],
        };
        let outcome = (|| -> Result<Option<(Vec<Point>, usize)>, RouteErr> {
            for &avoid in passes {
                let arc_count = self.rc.topologies[container].as_ref().unwrap().arc_count();
                self.memo.begin(arc_count);
                let mut ai = 0;
                while ai < attempts.len() {
                    let (s, e) = (attempts[ai].start, attempts[ai].end);
                    macro_rules! fail {
                        () => {{
                            if ai == 0 && !alternatives_added {
                                alternatives_added = true;
                                let starts = alternatives(self, true)?;
                                let ends = alternatives(self, false)?;
                                for alt in &ends {
                                    attempts.push(Attempt {
                                        start,
                                        end: alt.attachment,
                                        select: alt.select.into_iter().collect(),
                                    });
                                }
                                for alt in &starts {
                                    attempts.push(Attempt {
                                        start: alt.attachment,
                                        end,
                                        select: alt.select.into_iter().collect(),
                                    });
                                }
                                for sa in &starts {
                                    for ea in &ends {
                                        attempts.push(Attempt {
                                            start: sa.attachment,
                                            end: ea.attachment,
                                            select: sa
                                                .select
                                                .into_iter()
                                                .chain(ea.select)
                                                .collect(),
                                        });
                                    }
                                }
                            }
                            ai += 1;
                            continue;
                        }};
                    }
                    if are_exactly_axis_aligned(s.connect, e.connect) {
                        let direct = normalize_polyline(&[s.port, s.connect, e.connect, e.port]);
                        let occupied_conflict = avoid
                            && match occupied {
                                Some(c) => {
                                    self.occupancy_for(c).conflicts_with_route(&direct, pair)
                                }
                                None => false,
                            };
                        if validate_container_segment(
                            ctx,
                            &direct,
                            Some(s.owner),
                            Some(e.owner),
                            container,
                        ) && route_satisfies_pair_constraints(&direct, pair_routes)
                            && !occupied_conflict
                        {
                            return Ok(Some((direct, ai)));
                        }
                    }
                    let rc = &mut self.rc;
                    assert_budget(rc.search_budget)?;
                    let topology = rc.topologies[container].as_ref().unwrap();
                    let overlay = self.overlays[container].as_mut().unwrap();
                    let (sid, tid, live) = overlay_ids(
                        topology,
                        overlay,
                        rc.base_estimated_bytes,
                        s.connect,
                        e.connect,
                        &[],
                    )?;
                    if live > DEFAULT_MAX_ROUTING_ESTIMATED_BYTES {
                        return Err(RouteErr::Limit {
                            reason: super::LimitReason::EstimatedMemory,
                            invocation: false,
                        });
                    }
                    let (Some(sid), Some(tid)) = (sid, tid) else {
                        fail!();
                    };
                    let options = SearchOptions {
                        endpoint_rank: 0.0,
                        initial_orientation: search_orientation(s.side),
                        initial_side: Some(s.side),
                        initial_length: (s.port.x - s.connect.x).abs()
                            + (s.port.y - s.connect.y).abs(),
                        target_orientation: search_orientation(e.side),
                        target_side: Some(e.side),
                        target_length: (e.port.x - e.connect.x).abs()
                            + (e.port.y - e.connect.y).abs(),
                        estimated_bytes_base: live,
                    };
                    let graph = Graph {
                        base: topology,
                        ov: overlay,
                    };
                    let occ = match occupied {
                        Some(c) => self.modes.occupancy[c].as_mut(),
                        None => None,
                    };
                    let use_arc = !pair_routes.is_empty() || avoid;
                    let mut occ = occ;
                    let mut allowed = |from: Point, to: Point| {
                        (pair_routes.is_empty() || pair_arc_allowed(from, to, &pair_segments))
                            && !(avoid
                                && occ
                                    .as_mut()
                                    .is_some_and(|o| o.conflicts_with_arc(from, to, pair)))
                    };
                    let route = find_shortest_route(
                        &graph,
                        sid,
                        tid,
                        &options,
                        &mut self.ws,
                        &mut rc.search_budget,
                        if use_arc { Some(&mut allowed) } else { None },
                        Some(&mut self.memo),
                    )?;
                    let Some(route) = route else {
                        fail!();
                    };
                    let mut raw = Vec::with_capacity(route.points.len() + 2);
                    raw.push(s.port);
                    raw.extend_from_slice(&route.points);
                    raw.push(e.port);
                    let points = normalize_polyline(&raw);
                    let conflict = avoid
                        && match occupied {
                            Some(c) => self.occupancy_for(c).conflicts_with_route(&points, pair),
                            None => false,
                        };
                    if !validate_container_segment(
                        ctx,
                        &points,
                        Some(s.owner),
                        Some(e.owner),
                        container,
                    ) || !route_satisfies_pair_constraints(&points, pair_routes)
                        || conflict
                    {
                        fail!();
                    }
                    return Ok(Some((points, ai)));
                }
            }
            Ok(None)
        })();
        match outcome {
            Ok(Some((points, ai))) => {
                for &(key, portal, coordinate) in &attempts[ai].select {
                    self.portals.insert(key, portal);
                    self.prepared.demand_coords.insert(key, coordinate);
                }
                Ok(points)
            }
            Ok(None) => {
                let compatibility = legacy.route(ctx, root)?;
                if validate_container_segment(
                    ctx,
                    &compatibility,
                    Some(start.owner),
                    Some(end.owner),
                    container,
                ) && (route_satisfies_pair_constraints(&compatibility, pair_routes)
                    || (allow_shared && route_has_distinct_pair_ports(&compatibility, pair_routes)))
                {
                    return Ok(compatibility);
                }
                let key =
                    |p: Point| format!("{}:{}", crate::dom::js_num(p.x), crate::dom::js_num(p.y));
                Err(route_not_found(format!(
                    "No hierarchy route for \"{edge_id}\" in \"{}\" from {} to {}",
                    ctx.cid_str(container),
                    key(start.connect),
                    key(end.connect)
                )))
            }
            Err(RouteErr::Limit { .. }) => fallback(),
            Err(e) => Err(e),
        }
    }

    /// `validatedCompatibilitySegment`.
    fn validated_compatibility_segment(
        &self,
        edge_id: &str,
        container: Cid,
        start: &Attachment,
        end: &Attachment,
        legacy: &Legacy,
    ) -> Result<Vec<Point>, RouteErr> {
        let points = legacy.route(self.ctx, self.root)?;
        if validate_container_segment(
            self.ctx,
            &points,
            Some(start.owner),
            Some(end.owner),
            container,
        ) {
            return Ok(points);
        }
        Err(route_not_found(format!(
            "Invalid compatibility route for \"{edge_id}\""
        )))
    }

    fn lca_attachment(&mut self, plan: &Plan, role: u8) -> Result<Attachment, RouteErr> {
        let endpoint = plan.endpoint(role);
        let index = endpoint.chain.len() - 1;
        let fin = &endpoint.chain[index];
        if endpoint.boundary {
            group_boundary_endpoint_attachment(
                self.ctx,
                fin.owner,
                fin.side,
                &plan.key(role, index),
                &self.prepared.demand_coords,
            )
        } else if endpoint.chain.len() > 1 {
            let portal = paired_portal(
                self.ctx,
                &mut self.portals,
                &self.prepared.demand_coords,
                plan,
                role,
                index,
            )?;
            Ok(portal_attachment(&portal, false))
        } else {
            item_segment_attachment(
                self.ctx,
                &self.prepared.demand_coords,
                plan,
                role,
                index,
                plan.lca,
            )
        }
    }

    fn route_plan(&mut self, pi: usize, allow_relaxation: bool) -> Result<(), RouteErr> {
        let plan = self.prepared.plans[pi].clone();
        let ctx = self.ctx;
        let edge_id = self.edge_id(&plan).to_string();
        let committed: Vec<Vec<Point>> = self
            .pair_routes
            .get(&plan.pair)
            .cloned()
            .unwrap_or_default();

        if plan.is_self_loop() {
            let (points, side, index) = self.sparse_self_loop(&plan, &committed)?;
            self.self_loop_counts.insert((plan.start, side), index + 1);
            self.points[plan.edge] = Some(points.clone());
            self.pair_routes.entry(plan.pair).or_default().push(points);
            return Ok(());
        }

        let use_sparse_lca = self.modes.sparse_lca[pi];
        let compat = if use_sparse_lca {
            None
        } else {
            Some(compatibility_lca_attachments(
                ctx,
                self.root,
                &plan,
                &self.prepared.demand_coords,
            )?)
        };
        let (lca_start, lca_end) = match compat {
            Some(pair) => pair,
            None => {
                let s = self.lca_attachment(&plan, ROLE_SOURCE)?;
                let e = self.lca_attachment(&plan, ROLE_TARGET)?;
                (s, e)
            }
        };
        let legacy = Legacy {
            container: plan.lca,
            start: lca_start,
            end: lca_end,
            lane: plan.lane_index,
        };
        let fast = self.modes.fast_routes[pi].clone();
        let lca_points = if let Some(route) = fast.clone() {
            route
        } else if self.prepared.eligible[pi] {
            let occupied =
                self.modes.occupancy[plan.lca].get_or_insert_with(RouteOccupancyIndex::default);
            let (sources, targets) = self.prepared.candidates[pi].as_ref().unwrap();
            sparse_same_container_route(
                ctx,
                self.root,
                &edge_id,
                &plan,
                sources,
                targets,
                &legacy,
                Search {
                    rc: &mut self.rc,
                    ws: &mut self.ws,
                    overlays: &mut self.overlays,
                    memo: &mut self.memo,
                },
                &committed,
                occupied,
                self.prepared.coordinated[pi],
            )?
        } else if use_sparse_lca {
            let target_alts = !plan.target.boundary && plan.target.chain.len() > 1;
            let source_alts = !plan.source.boundary && plan.source.chain.len() > 1;
            let plan_ref = &plan;
            let alternatives =
                move |s: &mut Session, is_start: bool| -> Result<Vec<Alt>, RouteErr> {
                    let (enabled, role) = if is_start {
                        (source_alts, ROLE_SOURCE)
                    } else {
                        (target_alts, ROLE_TARGET)
                    };
                    if !enabled {
                        return Ok(Vec::new());
                    }
                    let index = plan_ref.endpoint(role).chain.len() - 1;
                    alternative_paired_portals(
                        s.ctx,
                        &mut s.portals,
                        &s.prepared.demand_coords,
                        plan_ref,
                        role,
                        index,
                        false,
                    )
                };
            let occupied = if self.modes.overlap_avoidance {
                self.occupancy_for(plan.lca);
                Some(plan.lca)
            } else {
                None
            };
            self.sparse_container_segment(
                &edge_id,
                plan.lca,
                lca_start,
                lca_end,
                legacy,
                &committed,
                &alternatives,
                plan.bundle_size > 1,
                occupied,
                plan.pair,
            )?
        } else {
            self.validated_compatibility_segment(&edge_id, plan.lca, &lca_start, &lca_end, &legacy)?
        };

        let mut chains: [Vec<Vec<Point>>; 2] = [Vec::new(), Vec::new()];
        for role in [ROLE_SOURCE, ROLE_TARGET] {
            if !self.modes.sparse_hierarchy[pi] {
                for (c, s, e) in compatibility_hierarchy_attachments(
                    ctx,
                    self.root,
                    &plan,
                    role,
                    &self.prepared.demand_coords,
                )? {
                    let legacy = Legacy {
                        container: c,
                        start: s,
                        end: e,
                        lane: plan.lane_index,
                    };
                    let points =
                        self.validated_compatibility_segment(&edge_id, c, &s, &e, &legacy)?;
                    chains[role as usize].push(points);
                }
                continue;
            }
            let len = plan.endpoint(role).chain.len();
            for index in 0..len.saturating_sub(1) {
                let to_owner = plan.endpoint(role).chain[index + 1].owner;
                let start = if index == 0 {
                    item_segment_attachment(
                        ctx,
                        &self.prepared.demand_coords,
                        &plan,
                        role,
                        index,
                        to_owner,
                    )?
                } else {
                    let portal = paired_portal(
                        ctx,
                        &mut self.portals,
                        &self.prepared.demand_coords,
                        &plan,
                        role,
                        index,
                    )?;
                    portal_attachment(&portal, false)
                };
                let portal = paired_portal(
                    ctx,
                    &mut self.portals,
                    &self.prepared.demand_coords,
                    &plan,
                    role,
                    index + 1,
                )?;
                let end = portal_attachment(&portal, true);
                let legacy = Legacy {
                    container: to_owner,
                    start,
                    end,
                    lane: plan.lane_index,
                };
                let plan_ref = &plan;
                let alternatives =
                    move |s: &mut Session, is_start: bool| -> Result<Vec<Alt>, RouteErr> {
                        if is_start {
                            if index == 0 {
                                alternative_item_attachments(
                                    s.ctx,
                                    &s.prepared.demand_coords,
                                    plan_ref,
                                    role,
                                    index,
                                    to_owner,
                                )
                            } else {
                                Ok(Vec::new())
                            }
                        } else {
                            alternative_paired_portals(
                                s.ctx,
                                &mut s.portals,
                                &s.prepared.demand_coords,
                                plan_ref,
                                role,
                                index + 1,
                                true,
                            )
                        }
                    };
                let points = self.sparse_container_segment(
                    &edge_id,
                    to_owner,
                    start,
                    end,
                    legacy,
                    &committed,
                    &alternatives,
                    plan.bundle_size > 1,
                    None,
                    plan.pair,
                )?;
                chains[role as usize].push(points);
            }
        }
        let [source_chains, target_chains] = chains;
        let reversed: Vec<Vec<Point>> = target_chains
            .iter()
            .rev()
            .map(|c| c.iter().rev().copied().collect())
            .collect();
        let mut all: Vec<&[Point]> = Vec::new();
        all.extend(source_chains.iter().map(|c| c.as_slice()));
        all.push(&lca_points);
        all.extend(reversed.iter().map(|c| c.as_slice()));
        let points = combine_point_chains(&all);

        let satisfies = route_satisfies_pair_constraints(&points, &committed);
        let relax = !satisfies
            && plan.bundle_size > 1
            && plan.source.chain.len() + plan.target.chain.len() > 2
            && route_has_distinct_pair_ports(&points, &committed);
        if plan.bundle_size > 1 && !satisfies && (!relax || !allow_relaxation) {
            let RouteErr::Grid { code, message, .. } =
                route_not_found(format!("No distinct lane route for \"{edge_id}\""))
            else {
                unreachable!()
            };
            return Err(RouteErr::Grid {
                code,
                message,
                pair_separation: relax,
            });
        }
        self.points[plan.edge] = Some(points.clone());
        self.pair_routes.entry(plan.pair).or_default().push(points);
        if fast.is_none() {
            self.occupancy_for(plan.lca).add(&lca_points, plan.pair);
        }
        Ok(())
    }

    fn route_bundle(&mut self, plans: &[usize]) -> Result<(), RouteErr> {
        let strict = plans.len() > 1
            && plans.len() <= 8
            && plans
                .iter()
                .all(|&pi| !self.prepared.plans[pi].is_self_loop());
        if !strict {
            for &pi in plans {
                self.route_plan(pi, true)?;
            }
            return Ok(());
        }
        // createBundleCheckpoint
        let first = &self.prepared.plans[plans[0]];
        let (pair, lca) = (first.pair, first.lca);
        let occupancy_size = self.occupancy_for(lca).size();
        let pair_routes = self.pair_routes.get(&pair).cloned();
        let mut keys: Vec<DemandKey> = Vec::new();
        for &pi in plans {
            let plan = &self.prepared.plans[pi];
            for role in [ROLE_SOURCE, ROLE_TARGET] {
                for i in 0..plan.endpoint(role).chain.len() {
                    let k = plan.key(role, i);
                    if !keys.contains(&k) {
                        keys.push(k);
                    }
                }
            }
        }
        let saved: Vec<(DemandKey, Option<PairedPortal>, Option<f64>)> = keys
            .iter()
            .map(|k| {
                (
                    *k,
                    self.portals.get(k).copied(),
                    self.prepared.demand_coords.get(k).copied(),
                )
            })
            .collect();
        let edge_points: Vec<(usize, Option<Vec<Point>>)> = plans
            .iter()
            .map(|&pi| {
                let e = self.prepared.plans[pi].edge;
                (e, self.points[e].clone())
            })
            .collect();

        let mut initial = Ok(());
        for &pi in plans {
            if let Err(e) = self.route_plan(pi, false) {
                initial = Err(e);
                break;
            }
        }
        let error = match initial {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        // restoreBundleCheckpoint
        self.occupancy_for(lca).truncate(occupancy_size);
        match pair_routes {
            Some(r) => {
                self.pair_routes.insert(pair, r);
            }
            None => {
                self.pair_routes.remove(&pair);
            }
        }
        for (k, portal, coordinate) in saved {
            match portal {
                Some(p) => {
                    self.portals.insert(k, p);
                }
                None => {
                    self.portals.remove(&k);
                }
            }
            match coordinate {
                Some(c) => {
                    self.prepared.demand_coords.insert(k, c);
                }
                None => {
                    self.prepared.demand_coords.remove(&k);
                }
            }
        }
        for (e, points) in edge_points {
            self.points[e] = points;
        }
        if !matches!(
            error,
            RouteErr::Grid {
                pair_separation: true,
                ..
            }
        ) {
            return Err(error);
        }
        for &pi in plans {
            self.route_plan(pi, true)?;
        }
        Ok(())
    }
}
