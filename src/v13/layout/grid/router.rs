//! Ports `packages/layout-grid/src/router.ts` (Mermaid 13.0.0): every edge gets a route at
//! right angles that runs through no node, through no group that holds neither of its ends and
//! through no group title, found by a search over one sparse lattice for the whole diagram.
//!
//! Edges are routed one after another, edges whose ends face each other first, then by length.
//! Each route takes its ports and lines, and later routes pay to share them. The search budget
//! counts expanded states: an edge whose search runs out of it gets a direct route, and the
//! engine warns once (`GRID_ROUTE_BUDGET_EXHAUSTED`). Where there is no route at all the layout
//! fails (`GRID_ROUTE_NOT_FOUND`).

use crate::grid::hash::HashMap;
use std::cmp::Ordering;

use super::cmp_units;
use super::edges::{route, to_route, Rect};
use super::lattice::{build_lattice, is_level, mark, Lattice};
use super::lines::{lattice_lines, Demand, CORNER, SLOT};
use super::loops::{loop_on, mast_on, Loop, Mast};
use super::ports::{ports_of, side_of, End, Taken};
use super::scene::{around, Scene};
use super::search::{search, workspace, Budget, Found, Port, Query, Workspace};
use crate::v13::core::layout::types::{
    LayoutEdge, LayoutError, LayoutGraph, LayoutModelEdge, LayoutWarning, Point, Side,
};
use crate::v13::core::svg::escape::{js_max, js_min};

/// `Limits`: the bounds of one layout's routing, all counts of work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Limits {
    /// The most crossings the lattice may have.
    pub vertices: f64,
    /// The most states one search may expand.
    pub search: f64,
    /// The states after which a search takes the best route it has found so far.
    pub enough: f64,
    /// The most states all the searches of one layout may expand.
    pub total: f64,
}

/// `LIMITS`.
pub(crate) const LIMITS: Limits = Limits {
    vertices: 300_000.0,
    search: 100_000.0,
    enough: 2_000.0,
    total: 2_000_000.0,
};

/// The most edges for which every search may turn anywhere.
const MANY: usize = 64;
/// The most crossings a lattice of every line may have.
const FINE: f64 = 50_000.0;
/// How far beside a box's row or column a route of a large diagram may turn.
const BAND: f64 = 64.0;

/// `Plan`: one edge as the router sees it.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    /// The edge's index in the graph.
    pub index: usize,
    /// The boxes of its source and target, by scene index.
    pub s: usize,
    pub t: usize,
    /// The two boxes it joins, whichever way round.
    pub pair: (usize, usize),
    /// Its lane's offset from the middle of its bundle of parallel edges.
    pub lane: f64,
    /// Its route as lattice crossings, when the search found one.
    pub path: Option<Vec<i32>>,
    /// The ports its route took, at its source and its target.
    pub taken: Option<[Taken; 2]>,
}

/// `Routing`: the state of one layout's routing.
pub(crate) struct Routing<'g> {
    pub graph: &'g LayoutGraph,
    pub scene: Scene<'g>,
    pub plans: Vec<Plan>,
    /// The plans that are not self-loops, in routing order.
    pub order: Vec<usize>,
    pub l: Option<Lattice>,
    pub ws: Option<Workspace>,
    pub budget: Budget,
    /// The ports taken on each box, by scene index.
    pub taken: Vec<Vec<Taken>>,
    /// How many loops each side of each box has.
    pub loops: HashMap<(usize, Side), u32>,
    /// The edges the budget did not reach, which got a direct route (edge indices).
    pub direct: Vec<usize>,
    /// Where each self-loop's label goes, by edge index.
    pub loop_labels: HashMap<usize, Point>,
    /// Each edge's route, by edge index.
    pub edges: Vec<Option<LayoutModelEdge>>,
}

fn centre(r: &Rect) -> (f64, f64) {
    ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0)
}

/// `shared`: the middle of the stretch two spans share, when they share one.
fn shared(a0: f64, a1: f64, b0: f64, b1: f64) -> Option<f64> {
    let lo = js_max(a0, b0);
    let hi = js_min(a1, b1);
    (lo < hi).then_some((lo + hi) / 2.0)
}

/// `plansOf`: each edge's plan, parallel and reverse edges given lanes `SLOT` apart.
fn plans_of(graph: &LayoutGraph, scene: &Scene<'_>) -> Vec<Plan> {
    let mut plans: Vec<Plan> = graph
        .edges
        .iter()
        .enumerate()
        .map(|(index, e)| {
            let s = scene.at[e.source.as_str()];
            let t = scene.at[e.target.as_str()];
            Plan {
                index,
                s,
                t,
                pair: (s.min(t), s.max(t)),
                lane: 0.0,
                path: None,
                taken: None,
            }
        })
        .collect();
    let mut bundles: Vec<Vec<usize>> = Vec::new();
    let mut of: HashMap<(usize, usize), usize> = HashMap::default();
    for (k, p) in plans.iter().enumerate() {
        if p.s == p.t {
            continue;
        }
        match of.get(&p.pair) {
            Some(&b) => bundles[b].push(k),
            None => {
                of.insert(p.pair, bundles.len());
                bundles.push(vec![k]);
            }
        }
    }
    for mut bundle in bundles {
        // One way first, then the other, each by id.
        bundle.sort_by(|&a, &b| {
            let (pa, pb) = (&plans[a], &plans[b]);
            (pa.s > pa.t)
                .cmp(&(pb.s > pb.t))
                .then_with(|| cmp_units(&graph.edges[pa.index].id, &graph.edges[pb.index].id))
        });
        let n = bundle.len() as f64;
        for (k, &p) in bundle.iter().enumerate() {
            plans[p].lane = (k as f64 - (n - 1.0) / 2.0) * SLOT;
        }
    }
    plans
}

/// `facing`: the two boxes of `p` face each other, their spans on one axis overlap.
fn facing(scene: &Scene<'_>, p: &Plan) -> bool {
    let a = &scene.boxes[p.s].r;
    let b = &scene.boxes[p.t].r;
    shared(a.x0, a.x1, b.x0, b.x1).is_some() || shared(a.y0, a.y1, b.y0, b.y1).is_some()
}

fn cmp_f(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// `ordered`: the plans that are not self-loops, in the order they are routed.
fn ordered(graph: &LayoutGraph, scene: &Scene<'_>, plans: &[Plan]) -> Vec<usize> {
    let mut keyed: Vec<(usize, bool, f64)> = plans
        .iter()
        .enumerate()
        .filter(|(_, p)| p.s != p.t)
        .map(|(k, p)| {
            let a = centre(&scene.boxes[p.s].r);
            let b = centre(&scene.boxes[p.t].r);
            (k, facing(scene, p), (a.0 - b.0).abs() + (a.1 - b.1).abs())
        })
        .collect();
    keyed.sort_by(|a, b| {
        let (ea, eb) = (
            &graph.edges[plans[a.0].index],
            &graph.edges[plans[b.0].index],
        );
        b.1.cmp(&a.1)
            .then_with(|| cmp_f(a.2, b.2))
            .then_with(|| cmp_units(&ea.source, &eb.source))
            .then_with(|| cmp_units(&ea.target, &eb.target))
            .then_with(|| cmp_units(&ea.id, &eb.id))
    });
    keyed.into_iter().map(|k| k.0).collect()
}

/// `wants`: where `p` wants its ports.
fn wants(scene: &Scene<'_>, p: &Plan) -> (Option<f64>, Option<f64>) {
    let a = &scene.boxes[p.s].r;
    let b = &scene.boxes[p.t].r;
    let x = shared(a.x0, a.x1, b.x0, b.x1);
    let y = shared(a.y0, a.y1, b.y0, b.y1);
    // A group and a box in it share both; neither then says where the edge should run.
    if x.is_some() && y.is_some() {
        (None, None)
    } else {
        (x, y)
    }
}

/// `demandsOf`: what the edges ask of the lines through their boxes, by box, first use first.
fn demands_of(scene: &Scene<'_>, plans: &[Plan]) -> Vec<(usize, Demand)> {
    let mut demands: Vec<(usize, Demand)> = Vec::new();
    let mut of: HashMap<usize, usize> = HashMap::default();
    for p in plans {
        let w = if p.s == p.t {
            (None, None)
        } else {
            wants(scene, p)
        };
        for b in [p.s, p.t] {
            let k = *of.entry(b).or_insert_with(|| {
                demands.push((b, Demand::default()));
                demands.len() - 1
            });
            let d = &mut demands[k].1;
            d.degree += 1;
            // `offsets` is a `Set`: one entry per value (`SameValueZero`).
            if p.lane != 0.0 && !d.offsets.contains(&p.lane) {
                d.offsets.push(p.lane);
            }
            if let Some(x) = w.0 {
                d.xs.push(x + p.lane);
            }
            if let Some(y) = w.1 {
                d.ys.push(y + p.lane);
            }
        }
    }
    demands
}

/// `startRouting`: starts the routing of `graph`, whose boxes are in `scene`.
pub(crate) fn start_routing<'g>(
    graph: &'g LayoutGraph,
    scene: Scene<'g>,
    limits: &Limits,
) -> Routing<'g> {
    let plans = plans_of(graph, &scene);
    let order = ordered(graph, &scene, &plans);
    let boxes = scene.boxes.len();
    let mut r = Routing {
        graph,
        plans,
        order,
        l: None,
        ws: None,
        budget: Budget {
            total: limits.total,
            search: limits.search,
            enough: limits.enough,
        },
        taken: vec![Vec::new(); boxes],
        loops: HashMap::default(),
        direct: Vec::new(),
        loop_labels: HashMap::default(),
        edges: vec![None; graph.edges.len()],
        scene,
    };
    if r.order.is_empty() {
        return r;
    }
    // Every line where the lattice stays small; else the coarse lines.
    let demands = demands_of(&r.scene, &r.plans);
    let most = |v: f64| -> usize {
        if v.is_nan() || v < 0.0 {
            0
        } else if v >= usize::MAX as f64 {
            usize::MAX
        } else {
            v.floor() as usize
        }
    };
    r.l = build_lattice(
        &r.scene,
        &lattice_lines(&r.scene, &demands, false),
        most(js_min(FINE, limits.vertices)),
    )
    .or_else(|| {
        build_lattice(
            &r.scene,
            &lattice_lines(&r.scene, &demands, true),
            most(limits.vertices),
        )
    });
    if let Some(l) = &r.l {
        r.ws = Some(workspace(l, boxes));
    }
    r
}

/// The two ends of `p` as `endOf` gives them, for `ports_of`.
fn ends_of<'a>(r: &'a Routing<'_>, p: &Plan) -> [End<'a>; 2] {
    let scene = &r.scene;
    let w = wants(scene, p);
    let end = |own: usize, other: usize| -> End<'a> {
        let b = scene.boxes[own].r;
        let mid = centre(&b);
        End {
            r: b,
            inside: around(scene, other).contains(&own),
            want: (w.0.unwrap_or(mid.0) + p.lane, w.1.unwrap_or(mid.1) + p.lane),
            pair: p.pair,
            taken: &r.taken[own],
            title: scene.titles[own].map(|t| scene.boxes[t].r),
        }
    };
    [end(p.s, p.t), end(p.t, p.s)]
}

/// `notFound`: `GRID_ROUTE_NOT_FOUND`.
fn not_found(e: &LayoutEdge, why: &str) -> LayoutError {
    LayoutError::new(format!(
        "No route for edge \"{}\" from \"{}\" to \"{}\": {why}. Give the boxes more room with grid.rowGap, grid.columnGap or grid.cellGap, or place them in other cells.",
        e.id, e.source, e.target
    ))
}

/// `turnsOf`: the crossings of `path` as flat `[x, y, …]`, the ones a straight run passes
/// left out.
fn turns_of(l: &Lattice, path: &[i32]) -> Vec<f64> {
    let mut out = Vec::new();
    let n = path.len();
    for k in 0..n {
        let v = path[k] as usize;
        let turn = k == 0
            || k == n - 1
            || is_level(l, path[k - 1] as usize, v) != is_level(l, v, path[k + 1] as usize);
        if turn {
            out.push(l.x[v]);
            out.push(l.y[v]);
        }
    }
    out
}

/// `heading`: the direction of the arc from crossing `a` to its neighbour `b`.
fn heading(l: &Lattice, a: usize, b: usize) -> usize {
    if is_level(l, a, b) {
        if l.x[b] > l.x[a] {
            0
        } else {
            2
        }
    } else if l.y[b] > l.y[a] {
        1
    } else {
        3
    }
}

/// `release`: gives up a taken port (one entry equal to `t`; the lists are read as sets).
fn release(r: &mut Routing<'_>, b: usize, t: &Taken) {
    let list = &mut r.taken[b];
    if let Some(i) = list.iter().position(|x| x == t) {
        list.remove(i);
    }
}

/// `commit`: takes `path` as the route of plan `k`.
fn commit(r: &mut Routing<'_>, k: usize, path: Vec<i32>, inside: [bool; 2]) {
    let l = r.l.as_mut().expect("lattice");
    mark(l, &path, 1);
    let last = path.len() - 1;
    let sides = [
        side_of(
            inside[0],
            heading(l, path[0] as usize, path[1] as usize),
            true,
        ),
        side_of(
            inside[1],
            heading(l, path[last - 1] as usize, path[last] as usize),
            false,
        ),
    ];
    let along = |side: Side, v: i32| -> f64 {
        if matches!(side, Side::Left | Side::Right) {
            l.y[v as usize]
        } else {
            l.x[v as usize]
        }
    };
    let p = &r.plans[k];
    let taken = [
        Taken {
            side: sides[0],
            at: along(sides[0], path[0]),
            pair: p.pair,
        },
        Taken {
            side: sides[1],
            at: along(sides[1], path[last]),
            pair: p.pair,
        },
    ];
    let points = to_route(&turns_of(l, &path));
    let (s, t, index) = (p.s, p.t, p.index);
    r.taken[s].push(taken[0]);
    r.taken[t].push(taken[1]);
    let p = &mut r.plans[k];
    p.path = Some(path);
    p.taken = Some(taken);
    r.edges[index] = Some(LayoutModelEdge {
        points,
        label: None,
        start_label: None,
        end_label: None,
        ports: (sides[0], sides[1]),
        curve: None,
        radius: None,
    });
}

/// `Withdrawn`: a route as `withdraw` hands it back, for `reinstate`.
pub(crate) struct Withdrawn {
    path: Vec<i32>,
    taken: [Taken; 2],
    edge: Option<LayoutModelEdge>,
}

/// `withdraw`: gives up the route of plan `k`, which the search found.
pub(crate) fn withdraw(r: &mut Routing<'_>, k: usize) -> Withdrawn {
    let p = &r.plans[k];
    let path = p.path.clone().expect("a searched route");
    let taken = p.taken.expect("a searched route");
    let edge = r.edges[p.index].clone();
    let (s, t) = (p.s, p.t);
    mark(r.l.as_mut().expect("lattice"), &path, -1);
    release(r, s, &taken[0]);
    release(r, t, &taken[1]);
    Withdrawn { path, taken, edge }
}

/// `reinstate`: gives plan `k` the route back that `withdraw` took.
pub(crate) fn reinstate(r: &mut Routing<'_>, k: usize, old: Withdrawn) {
    mark(r.l.as_mut().expect("lattice"), &old.path, 1);
    let (s, t, index) = (r.plans[k].s, r.plans[k].t, r.plans[k].index);
    r.taken[s].push(old.taken[0]);
    r.taken[t].push(old.taken[1]);
    let p = &mut r.plans[k];
    p.path = Some(old.path);
    p.taken = Some(old.taken);
    r.edges[index] = old.edge;
}

/// `turnZones`: where a route of a large diagram tries to turn before it may turn anywhere.
fn turn_zones(scene: &Scene<'_>, p: &Plan) -> [[Rect; 4]; 2] {
    let grow = |i: usize| {
        let b = scene.boxes[i].r;
        Rect {
            x0: b.x0 - BAND,
            y0: b.y0 - BAND,
            x1: b.x1 + BAND,
            y1: b.y1 + BAND,
        }
    };
    let (a, b) = (grow(p.s), grow(p.t));
    let row = |r: Rect| Rect {
        x0: f64::NEG_INFINITY,
        x1: f64::INFINITY,
        ..r
    };
    let column = |r: Rect| Rect {
        y0: f64::NEG_INFINITY,
        y1: f64::INFINITY,
        ..r
    };
    [
        [
            a,
            b,
            Rect {
                x0: a.x0,
                x1: a.x1,
                y0: b.y0,
                y1: b.y1,
            },
            Rect {
                x0: b.x0,
                x1: b.x1,
                y0: a.y0,
                y1: a.y1,
            },
        ],
        [row(a), column(a), row(b), column(b)],
    ]
}

/// `find`: searches for the route of plan `k`.
fn find(r: &mut Routing<'_>, k: usize) -> (Found, [bool; 2]) {
    let p = &r.plans[k];
    let (Some(l), Some(_)) = (&r.l, &r.ws) else {
        return (Found::Budget, [false; 2]);
    };
    let ends = ends_of(r, p);
    let inside = [ends[0].inside, ends[1].inside];
    let mut from: Vec<Port> = Vec::new();
    let mut to: Vec<Port> = Vec::new();
    ports_of(l, &ends[0], true, &mut from);
    ports_of(l, &ends[1], false, &mut to);
    let goal = ends[1].r;
    let mut open = around(&r.scene, p.s);
    open.extend(around(&r.scene, p.t));
    let zones = (r.order.len() > MANY).then(|| turn_zones(&r.scene, p));
    let self_ = p.index as i32 + 1;
    let ws = r.ws.as_mut().expect("workspace");
    let l = r.l.as_ref().expect("lattice");
    let mut q = Query {
        from: &from,
        to: &to,
        goal,
        inside: inside[1],
        self_,
        turns: None,
    };
    // In a large diagram a route first tries to turn only where a short route would.
    if let Some(zones) = &zones {
        for turns in zones {
            for &g in &open {
                ws.open[g + 1] = ws.now.wrapping_add(1);
            }
            q.turns = Some(turns);
            let near = search(l, ws, &q, &mut r.budget);
            if !matches!(near, Found::None) {
                return (near, inside);
            }
        }
    }
    for &g in &open {
        ws.open[g + 1] = ws.now.wrapping_add(1);
    }
    q.turns = None;
    (search(l, ws, &q, &mut r.budget), inside)
}

/// `direct`: a route straight between the boxes of plan `k`, around nothing.
fn direct(r: &mut Routing<'_>, k: usize) {
    let p = &r.plans[k];
    r.direct.push(p.index);
    let d = route(&r.scene.boxes[p.s].r, &r.scene.boxes[p.t].r);
    r.edges[p.index] = Some(LayoutModelEdge {
        points: to_route(&d.points),
        label: None,
        start_label: None,
        end_label: None,
        ports: d.ports,
        curve: None,
        radius: None,
    });
}

/// `routePlan`: routes plan `k`, again when it has a route; `Ok(false)` when the search did
/// not find one within its budget.
pub(crate) fn route_plan(r: &mut Routing<'_>, k: usize) -> Result<bool, LayoutError> {
    let (found, inside) = find(r, k);
    match found {
        Found::None => Err(not_found(
            &r.graph.edges[r.plans[k].index],
            "other boxes shut one of its ends in on every side",
        )),
        Found::Budget => Ok(false),
        Found::Path(path) => {
            commit(r, k, path, inside);
            Ok(true)
        }
    }
}

/// `overlap`: whether a loop that covers `a` comes closer to the box `b` than a route may.
fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x0 < b.x1 + CORNER && b.x0 - CORNER < a.x1 && a.y0 < b.y1 + CORNER && b.y0 - CORNER < a.y1
}

/// `loopSides`: the side each self-loop of the box is tried on, the least used first, never a
/// group's title side.
fn loop_sides(r: &Routing<'_>, s: usize) -> Vec<Side> {
    let b = r.scene.boxes[s].r;
    let title = r.scene.titles[s].map(|t| r.scene.boxes[t].r);
    let low = title.map(|t| t.y0 - b.y0 > b.y1 - t.y1);
    let load = |side: Side| -> f64 {
        r.taken[s].iter().filter(|t| t.side == side).count() as f64
            + f64::from(r.loops.get(&(s, side)).copied().unwrap_or(0))
    };
    let mut sides: Vec<Side> = [Side::Left, Side::Right, Side::Top, Side::Bottom]
        .into_iter()
        .filter(|&side| match low {
            None => true,
            Some(low) => side != if low { Side::Bottom } else { Side::Top },
        })
        .collect();
    sides.sort_by(|&a, &b| cmp_f(load(a), load(b)));
    sides
}

/// What a plain loop's two ports need of a side.
const LOOP_ROOM: f64 = 26.0;

/// `freeStretch`: the middle of the widest stretch of `side` of box `i` that no port is on,
/// and its length.
fn free_stretch(r: &Routing<'_>, i: usize, side: Side) -> (f64, f64) {
    let b = r.scene.boxes[i].r;
    let (lo, hi) = if matches!(side, Side::Left | Side::Right) {
        (b.y0, b.y1)
    } else {
        (b.x0, b.x1)
    };
    let mut stops: Vec<f64> = vec![lo];
    let mut ports: Vec<f64> = r.taken[i]
        .iter()
        .filter(|t| t.side == side)
        .map(|t| t.at)
        .collect();
    ports.sort_by(|a, b| cmp_f(*a, *b));
    stops.extend(ports);
    stops.push(hi);
    let mut best = ((lo + hi) / 2.0, 0.0);
    for k in 1..stops.len() {
        let length = stops[k] - stops[k - 1];
        if length > best.1 {
            best = ((stops[k] + stops[k - 1]) / 2.0, length);
        }
    }
    best
}

/// `Try`: a loop to try, its side, its shape, and whether it carries its label.
struct Try {
    side: Side,
    lp: Loop,
    labelled: bool,
}

/// `within`: whether `a` is inside `b`.
fn within(a: &Rect, b: &Rect) -> bool {
    a.x0 >= b.x0 && a.x1 <= b.x1 && a.y0 >= b.y0 && a.y1 <= b.y1
}

/// The most levels a mast is tried at, each way.
const LEVELS: usize = 6;

/// `masts`: the masts to try for the labelled self-loop of plan `k`.
fn masts(r: &Routing<'_>, k: usize, walls: &[Rect], sides: &[Side], out: &mut Vec<Try>) {
    let p = &r.plans[k];
    let b = r.scene.boxes[p.s];
    let bx = b.r;
    let parent = (b.parent >= 0).then(|| r.scene.boxes[b.parent as usize].r);
    let label = r.graph.edges[p.index].label.expect("a label");
    let levels = |up: bool| -> Vec<f64> {
        let mut beyond: Vec<f64> = std::iter::once(&bx)
            .chain(walls.iter())
            .map(|w| if up { w.y0 } else { w.y1 })
            .filter(|&v| if up { v <= bx.y0 } else { v >= bx.y1 })
            .collect();
        // `[...new Set(beyond)]`, then sorted, the nearest first.
        beyond.sort_by(|a, b| if up { cmp_f(*b, *a) } else { cmp_f(*a, *b) });
        beyond.dedup_by(|a, b| a == b);
        beyond.truncate(LEVELS);
        let d = if up { -1.0 } else { 1.0 };
        beyond.into_iter().map(|v| v + d * (CORNER + 1.0)).collect()
    };
    // Up before down, and at each level away from the box before back over it.
    let mut places: Vec<(f64, bool, bool)> = Vec::new();
    for up in [true, false] {
        for level in levels(up) {
            for away in [true, false] {
                places.push((level, up, away));
            }
        }
    }
    for &side in sides
        .iter()
        .filter(|s| matches!(s, Side::Left | Side::Right))
    {
        let (at, room) = free_stretch(r, p.s, side);
        for &(level, up, away) in &places {
            let lp = mast_on(
                &bx,
                side,
                label,
                &Mast {
                    at,
                    room,
                    level,
                    up,
                    away,
                },
            );
            if parent.is_none_or_holds(&lp.bounds) {
                out.push(Try {
                    side,
                    lp,
                    labelled: true,
                });
            }
        }
    }
}

trait Holds {
    fn is_none_or_holds(&self, bounds: &[Rect]) -> bool;
}

impl Holds for Option<Rect> {
    fn is_none_or_holds(&self, bounds: &[Rect]) -> bool {
        match self {
            None => true,
            Some(p) => bounds.iter().all(|b| within(b, p)),
        }
    }
}

/// `loopTries`: the loops to try for the self-loop of plan `k`, the best first.
fn loop_tries(r: &Routing<'_>, k: usize, walls: &[Rect]) -> Vec<Try> {
    let p = &r.plans[k];
    let bx = r.scene.boxes[p.s].r;
    let label = r.graph.edges[p.index].label;
    let sides = loop_sides(r, p.s);
    let count = |side: Side| f64::from(r.loops.get(&(p.s, side)).copied().unwrap_or(0));
    let ports = &r.taken[p.s];
    let mut tries: Vec<Try> = Vec::new();
    if label.is_some() {
        for &side in &sides {
            let at = ports
                .iter()
                .any(|t| t.side == side)
                .then(|| free_stretch(r, p.s, side).0);
            tries.push(Try {
                side,
                lp: loop_on(&bx, side, count(side), label, at, false),
                labelled: true,
            });
        }
        masts(r, k, walls, &sides, &mut tries);
    }
    // The sides whose widest stretch holds the loop's two ports first; the sort is stable.
    let cramped = |side: Side| -> u8 {
        u8::from(free_stretch(r, p.s, side).1 < LOOP_ROOM + 2.0 * SLOT * count(side))
    };
    let mut roomy = sides.clone();
    roomy.sort_by_key(|&s| cramped(s));
    for side in roomy {
        let at = free_stretch(r, p.s, side).0;
        for tight in [false, true] {
            tries.push(Try {
                side,
                lp: loop_on(&bx, side, count(side), None, Some(at), tight),
                labelled: false,
            });
        }
    }
    tries
}

/// `routeLoop`: routes the self-loop of plan `k`, the first of its loops clear of every other
/// box.
fn route_loop(r: &mut Routing<'_>, k: usize) -> Result<(), LayoutError> {
    let p = &r.plans[k];
    let s = p.s;
    let index = p.index;
    let mut open = around(&r.scene, s);
    open.push(s);
    let title = r.scene.titles[s];
    let walls: Vec<Rect> = r
        .scene
        .boxes
        .iter()
        .enumerate()
        .filter(|&(i, _)| !open.contains(&i) && Some(i) != title)
        .map(|(_, b)| b.r)
        .collect();
    let tries = loop_tries(r, k, &walls);
    let Some(hit) = tries.into_iter().find(|t| {
        !walls
            .iter()
            .any(|w| t.lp.bounds.iter().any(|b| overlap(w, b)))
    }) else {
        return Err(not_found(
            &r.graph.edges[index],
            "no side of the box has room for the loop",
        ));
    };
    *r.loops.entry((s, hit.side)).or_insert(0) += 1;
    if hit.labelled {
        r.loop_labels.insert(index, hit.lp.label);
    }
    r.edges[index] = Some(LayoutModelEdge {
        points: to_route(&hit.lp.points),
        label: None,
        start_label: None,
        end_label: None,
        ports: (hit.side, hit.side),
        curve: None,
        radius: None,
    });
    Ok(())
}

/// `routeAll`: routes every edge, and warns once when the budget was spent.
pub(crate) fn route_all(
    r: &mut Routing<'_>,
    warn: &mut Vec<LayoutWarning>,
) -> Result<(), LayoutError> {
    for i in 0..r.order.len() {
        let k = r.order[i];
        if !route_plan(r, k)? {
            direct(r, k);
        }
    }
    // Loops by id, so that they too come out the same whatever order the edges are given in.
    let mut loops: Vec<usize> = (0..r.plans.len())
        .filter(|&k| r.plans[k].s == r.plans[k].t)
        .collect();
    loops.sort_by(|&a, &b| {
        cmp_units(
            &r.graph.edges[r.plans[a].index].id,
            &r.graph.edges[r.plans[b].index].id,
        )
    });
    for k in loops {
        route_loop(r, k)?;
    }
    if let Some(&first) = r.direct.first() {
        let more = r.direct.len() - 1;
        warn.push(LayoutWarning {
            code: "GRID_ROUTE_BUDGET_EXHAUSTED",
            message: format!(
                "The grid layout spent its routing budget: edge \"{}\"{} is drawn straight between its boxes and may cross other boxes.",
                r.graph.edges[first].id,
                if more > 0 {
                    format!(" and {more} more")
                } else {
                    String::new()
                }
            ),
        });
    }
    Ok(())
}
