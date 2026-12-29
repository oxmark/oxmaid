//! Ports `packages/core/src/layout/layered/compound-place.ts` (Mermaid
//! 13.0.0): `place`, which lays every level out and puts the results in the
//! plane, and the pass that reads port hints off the routes.

use super::compound::{
    append_point, append_route, is_vertical, opposite, start_side, Compound, Frame, Level,
    PortEdge, BOTTOM, LEFT, TOP,
};
use super::compound_layer::{build_layer, laid_of, lay_out_level};
use super::compound_own::{
    band_top, clear_of, endpoint_below, own_band_height, rightmost_own_line, top_border_crossings,
    under_top_title, BandLevel,
};
use super::crossings::IN_LINE;
use super::layered::{jmax, js_order, orient, LNode, LayeredResult};

/// The port of group `port.inner`'s own level for the same edge end.
fn inner_port<'a>(c: &'a Compound, port: &PortEdge) -> &'a PortEdge {
    c.order[c.level_of[port.inner]].port(port.e * 2 + usize::from(!port.out))
}

/// Rank parents first to determine which group sides edges cross.
fn rank_parents(c: &mut Compound) {
    for q in 0..c.order.len() {
        for pi in 0..c.order[q].ports.len() {
            let port = &c.order[q].ports[pi];
            let (inner, e, out, side) = (port.inner, port.e, port.out, port.side);
            if c.nodes[inner].is_group && endpoint_below(inner, &c.edges[e], out) {
                let lq = c.level_of[inner];
                let i = c.order[lq].port_of[&(e * 2 + usize::from(!out))];
                c.order[lq].ports[i].side = side;
            }
        }
        if c.order[q].edges.is_empty() {
            continue;
        }
        let needed = c.order[q].edges.iter().any(|le| {
            let e = &c.edges[le.e];
            (c.nodes[le.a].is_group && e.src != le.a) || (c.nodes[le.b].is_group && e.dst != le.b)
        });
        if !needed {
            continue;
        }
        let layer = build_layer(c, q, false);
        let mut ledges = layer.ledges;
        orient(&layer.lnodes, &mut ledges);
        let start = start_side(c.order[q].dir);
        for i in 0..c.order[q].edges.len() {
            let le = c.order[q].edges[i];
            let a_above = !ledges[i].reversed;
            let (src, dst) = (c.edges[le.e].src, c.edges[le.e].dst);
            if c.nodes[le.a].is_group && src != le.a {
                let lq = c.level_of[le.a];
                let pi = c.order[lq].port_of[&(le.e * 2)];
                c.order[lq].ports[pi].side = if a_above { opposite(start) } else { start };
            }
            if c.nodes[le.b].is_group && dst != le.b {
                let lq = c.level_of[le.b];
                let pi = c.order[lq].port_of[&(le.e * 2 + 1)];
                c.order[lq].ports[pi].side = if a_above { start } else { opposite(start) };
            }
        }
    }
}

/// One level laid out: its content and box, and where its content sits in
/// the box.
struct Fit {
    q: usize,
    group: Option<usize>,
    vertical: bool,
    flip: bool,
    size: LayeredResult,
    dummies: Vec<i32>,
    content_w: f64,
    pad_top: f64,
    box_w: f64,
    box_h: f64,
    off_x: f64,
    off_y: f64,
}

#[inline]
fn across(flip: bool, size: &LayeredResult, ly: f64) -> f64 {
    if flip {
        size.height - ly
    } else {
        ly
    }
}

#[inline]
fn tx(f: &Fit, lx: f64, ly: f64) -> f64 {
    f.off_x
        + if f.vertical {
            lx
        } else {
            across(f.flip, &f.size, ly)
        }
}

#[inline]
fn ty(f: &Fit, lx: f64, ly: f64) -> f64 {
    f.off_y
        + if f.vertical {
            across(f.flip, &f.size, ly)
        } else {
            lx
        }
}

#[inline]
fn ftx(f: &Frame, lx: f64, ly: f64) -> f64 {
    f.off_x
        + if f.vertical {
            lx
        } else {
            across(f.flip, &f.size, ly)
        }
}

#[inline]
fn fty(f: &Frame, lx: f64, ly: f64) -> f64 {
    f.off_y
        + if f.vertical {
            across(f.flip, &f.size, ly)
        } else {
            lx
        }
}

/// The route points of `points` (x, y pairs in the layout) in the level's box.
fn convert(f: &Fit, points: &[f64]) -> Vec<f64> {
    let axis = if f.vertical { 0.0 } else { 1.0 };
    let mut out = Vec::with_capacity(points.len() / 2 * 3 + 3);
    let mut i = 0;
    while i + 1 < points.len() {
        out.push(tx(f, points[i], points[i + 1]));
        out.push(ty(f, points[i], points[i + 1]));
        out.push(axis);
        i += 2;
    }
    out
}

/// The height of the band for the labels of the group's edges to its own
/// members (#198), and widens the box for them right of the lines.
fn own_band(c: &Compound, f: &mut Fit, lnodes: &[LNode]) -> f64 {
    let Some(g) = f.group else { return 0.0 };
    let level = &c.order[f.q];
    let Some(own_idx) = c.own_of(level.id as usize) else {
        return 0.0;
    };
    let own: Vec<_> = own_idx.iter().map(|&i| c.own_edges[i]).collect();
    let labelled: Vec<&_> = own
        .iter()
        .filter(|o| c.edges[o.ei].label_w > 0.0)
        .map(|o| &c.edges[o.ei])
        .collect();
    if labelled.is_empty() {
        return 0.0;
    }
    let group = &c.nodes[g];
    let (vertical, flip, size) = (f.vertical, f.flip, f.size);
    let box_x = move |ln: &LNode| -> f64 {
        if vertical {
            ln.x
        } else {
            across(flip, &size, ln.y)
        }
    };
    let band = BandLevel {
        nodes: &c.nodes,
        edges: &c.edges,
        level,
        lnodes,
        local: &c.local,
        box_x: &box_x,
        grid: c.opt.grid,
    };
    let band_h = own_band_height(
        &labelled,
        band_top(group, c.opt.grid),
        c.own_gap_y,
        f.pad_top,
    );
    let mut widest = 0f64;
    for e in &labelled {
        widest = jmax(widest, e.label_w);
    }
    let crossing = top_border_crossings(&band, &f.dummies, c);
    let lines = rightmost_own_line(&band, &own);
    let right = clear_of(lines + c.own_gap_x, widest, &crossing, c.own_gap_x) + widest;
    f.box_w = if c.opt.grid {
        super::grid::widen(f.box_w, f.content_w, right)
    } else {
        jmax(f.box_w, 2.0 * (right + group.pad_x) - f.content_w)
    };
    band_h
}

/// Lays out level `q`'s content and sizes its box.
fn fit_level(c: &mut Compound, q: usize) -> (Fit, super::compound::LaidRef) {
    let id = c.order[q].id;
    let group = (id >= 0).then_some(id as usize);
    let dir = c.order[q].dir;
    let vertical = is_vertical(dir);
    let built = build_layer(c, q, true);
    let laid_ref = lay_out_level(c, q, built.lnodes, built.ledges);
    let size = laid_of(c, id, &laid_ref).size;
    let content_w = if vertical { size.width } else { size.height };
    let content_h = if vertical { size.height } else { size.width };
    let pad_top = group.map_or(0.0, |g| c.nodes[g].pad_top);
    let mut box_w = jmax(
        content_w + 2.0 * group.map_or(0.0, |g| c.nodes[g].pad_x),
        group.map_or(0.0, |g| c.nodes[g].min_w),
    );
    // On the grid a frame wider than its content (a long title) keeps the content centred.
    if c.opt.grid && !c.order[q].items.is_empty() {
        box_w = super::grid::centred(box_w, content_w);
    }
    let mut f = Fit {
        q,
        group,
        vertical,
        flip: matches!(
            dir,
            super::super::types::Dir::BT | super::super::types::Dir::RL
        ),
        size,
        dummies: built.dummies,
        content_w,
        pad_top,
        box_w,
        box_h: 0.0,
        off_x: 0.0,
        off_y: 0.0,
    };
    let band = {
        let laid = laid_of(c, id, &laid_ref);
        own_band(c, &mut f, &laid.lnodes)
    };
    let below = c.order[q].ports.iter().any(|p| p.below);
    let band_h = band + c.opt.port_sep * if below { 1.0 } else { 0.0 };
    f.box_h = content_h + pad_top + band_h + group.map_or(0.0, |g| c.nodes[g].pad_bottom);
    f.off_x = (f.box_w - content_w) / 2.0;
    if c.opt.grid {
        f.off_x = super::grid::floor_to(f.off_x);
    }
    f.off_y = pad_top + band_h;
    (f, laid_ref)
}

/// The route of a port that has a dummy node: the route `layered` found, to
/// the box's border.
fn dummy_port_route(c: &Compound, f: &Fit, port: &mut PortEdge, points: &[f64]) {
    let mut route = convert(f, points);
    let at = if port.out { route.len() - 3 } else { 0 };
    let mut bx = route[at];
    let mut by = route[at + 1];
    if port.side == TOP {
        let blocked = port.below
            && f.group.is_some_and(|g| {
                under_top_title(
                    &c.nodes[g],
                    f.box_w,
                    bx - f.box_w / 2.0,
                    c.m.end_label_across,
                )
            });
        by = if blocked { f.pad_top } else { 0.0 };
    } else if port.side == BOTTOM {
        by = f.box_h;
    } else if port.side == LEFT {
        bx = 0.0;
    } else {
        bx = f.box_w;
    }
    let axis = if f.vertical { 0.0 } else { 1.0 };
    if port.out {
        route.extend_from_slice(&[bx, by, axis]);
    } else {
        route.splice(0..0, [bx, by, axis]);
    }
    port.px = bx;
    port.py = by;
    port.route = route;
}

/// Where a straight port leaves its item: its own side, or for a group that
/// holds its edge's end, the group's own port.
fn straight_start(c: &Compound, port: &PortEdge) -> (f64, f64) {
    let item = &c.nodes[port.inner];
    if item.is_group && endpoint_below(port.inner, &c.edges[port.e], port.out) {
        let inner = inner_port(c, port);
        return (
            item.x + (inner.px - item.w / 2.0),
            item.y + (inner.py - item.h / 2.0),
        );
    }
    // On the grid, a line runs through the middle of a cell (D78).
    let mid = |v: f64| {
        if c.opt.grid {
            super::grid::mid_cell(v)
        } else {
            v
        }
    };
    match port.side {
        TOP => (mid(item.x), item.y - item.h / 2.0),
        BOTTOM => (mid(item.x), item.y + item.h / 2.0),
        LEFT => (item.x - item.w / 2.0, mid(item.y)),
        _ => (item.x + item.w / 2.0, mid(item.y)),
    }
}

/// The route of a port on a side the flow does not run through: straight
/// from its item to the border.
fn straight_port_route(f: &Fit, port: &mut PortEdge, (ix, iy): (f64, f64)) {
    let (bx, by) = match port.side {
        TOP => (ix, 0.0),
        BOTTOM => (ix, f.box_h),
        LEFT => (0.0, iy),
        _ => (f.box_w, iy),
    };
    let a = if port.side == TOP || port.side == BOTTOM {
        0.0
    } else {
        1.0
    };
    port.px = bx;
    port.py = by;
    port.route = if port.out {
        vec![ix, iy, a, bx, by, a]
    } else {
        vec![bx, by, a, ix, iy, a]
    };
}

/// Puts the level's items, edges and ports in its box.
fn place_in_box(c: &mut Compound, f: Fit, laid_ref: super::compound::LaidRef) {
    let q = f.q;
    let id = c.order[q].id;
    {
        let laid = laid_of(c, id, &laid_ref);
        let (lnodes, ledges) = (&laid.lnodes, &laid.ledges);
        let mut xy: Vec<(usize, f64, f64)> = Vec::with_capacity(c.order[q].items.len());
        for (i, &item) in c.order[q].items.iter().enumerate() {
            xy.push((
                item,
                tx(&f, lnodes[i].x, lnodes[i].y),
                ty(&f, lnodes[i].x, lnodes[i].y),
            ));
        }
        let mut labels: Vec<(usize, f64, f64)> = Vec::new();
        for (i, le) in c.order[q].edges.iter().enumerate() {
            let edge = &ledges[i];
            if c.edges[le.e].label_w > 0.0 {
                labels.push((
                    le.e,
                    tx(&f, edge.label_x, edge.label_y),
                    ty(&f, edge.label_x, edge.label_y),
                ));
            }
        }
        for (item, x, y) in xy {
            c.nodes[item].x = x;
            c.nodes[item].y = y;
        }
        for (e, x, y) in labels {
            c.edges[e].label_x = x;
            c.edges[e].label_y = y;
        }
    }
    let mut k = c.order[q].edges.len();
    let mut ports = std::mem::take(&mut c.order[q].ports);
    for (i, port) in ports.iter_mut().enumerate() {
        if f.dummies[i] >= 0 {
            let laid = laid_of(c, id, &laid_ref);
            let points = laid.ledges[k].points.clone();
            k += 1;
            dummy_port_route(c, &f, port, &points);
        } else {
            let start = straight_start(c, port);
            straight_port_route(&f, port, start);
        }
    }
    c.order[q].ports = ports;
    c.order[q].fit = Some(Frame {
        vertical: f.vertical,
        flip: f.flip,
        size: f.size,
        off_x: f.off_x,
        off_y: f.off_y,
        laid: laid_ref,
    });
    if let Some(g) = f.group {
        c.nodes[g].w = f.box_w;
        c.nodes[g].h = f.box_h;
    } else {
        c.total = super::compound::CompoundResult {
            width: f.box_w,
            height: f.box_h,
        };
    }
}

/// Lays out children first so their sizes are known.
fn fit_levels(c: &mut Compound) {
    for q in (0..c.order.len()).rev() {
        let (f, laid_ref) = fit_level(c, q);
        place_in_box(c, f, laid_ref);
    }
}

/// Moves each group's items by the group's own position, outermost first.
fn offset_levels(c: &mut Compound) {
    for q in 0..c.order.len() {
        let (ox, oy) = (c.order[q].x, c.order[q].y);
        for ii in 0..c.order[q].items.len() {
            let item = c.order[q].items[ii];
            let node = &mut c.nodes[item];
            node.x += ox;
            node.y += oy;
            if node.is_group {
                let (cx, cy) = (node.x - node.w / 2.0, node.y - node.h / 2.0);
                let child = &mut c.order[c.level_of[item]];
                child.x = cx;
                child.y = cy;
            }
        }
    }
}

/// The levels from the one holding `item` up to level `q`, nearest first.
fn levels_above(c: &Compound, q: usize, item: usize, up: &mut Vec<usize>) {
    up.clear();
    let id = c.order[q].id;
    let mut at = item;
    while at as i32 != id && c.nodes[at].parent != id {
        let p = c.nodes[at].parent;
        up.push(c.level_index(p));
        if p < 0 {
            break;
        }
        at = p as usize;
    }
}

/// An edge of level `q` as one route in the plane: out of its source's
/// groups, across the level, and into its target's; for an own edge
/// (`points` none), the level's port.
fn route_in_plane(c: &mut Compound, q: usize, ei: usize, li: Option<usize>, up: &mut Vec<usize>) {
    let mut route: Vec<f64> = Vec::new();
    let (src, dst) = (c.edges[ei].src, c.edges[ei].dst);
    levels_above(c, q, src, up);
    for &lq in up.iter() {
        let lv = &c.order[lq];
        append_route(&mut route, &lv.port(ei * 2).route, lv.x, lv.y);
    }
    let level = &c.order[q];
    if let Some(li) = li {
        let f = level.fit.as_ref().expect("placed level");
        let points = &c.frame_ledges(q)[li].points;
        let axis = if f.vertical { 0.0 } else { 1.0 };
        let mut i = 0;
        while i + 1 < points.len() {
            let (lx, ly) = (points[i], points[i + 1]);
            append_point(
                &mut route,
                ftx(f, lx, ly) + level.x,
                fty(f, lx, ly) + level.y,
                axis,
            );
            i += 2;
        }
    } else {
        let key = ei * 2 + usize::from(src as i32 == level.id);
        append_route(&mut route, &level.port(key).route, level.x, level.y);
    }
    levels_above(c, q, dst, up);
    for &lq in up.iter().rev() {
        let lv = &c.order[lq];
        append_route(&mut route, &lv.port(ei * 2 + 1).route, lv.x, lv.y);
    }
    let (lx, ly) = (c.order[q].x, c.order[q].y);
    let e = &mut c.edges[ei];
    e.route = route;
    if e.label_w > 0.0 {
        e.label_x += lx;
        e.label_y += ly;
    }
}

/// Lays every level out and puts the results in the plane.
pub(crate) fn place(c: &mut Compound) {
    rank_parents(c);
    fit_levels(c);
    offset_levels(c);
    let mut up = Vec::new();
    for q in 0..c.order.len() {
        for li in 0..c.order[q].edges.len() {
            let ei = c.order[q].edges[li].e;
            route_in_plane(c, q, ei, Some(li), &mut up);
        }
        for oi in 0..c.order[q].own.len() {
            let ei = c.order[q].own[oi].e;
            route_in_plane(c, q, ei, None, &mut up);
        }
    }
}

/// Where, in the group's box, the route of `port` goes on past the straight
/// run out of the port, or NaN where there is no such turn.
fn hint_of(c: &Compound, level: &Level, port: &PortEdge) -> f64 {
    let bx_ = &c.nodes[level.id as usize];
    let vertical = is_vertical(level.dir);
    let route = &c.edges[port.e].route;
    let bx = level.x + port.px;
    let by = level.y + port.py;
    let mut at: isize = -1;
    let mut k = 0;
    while k + 1 < route.len() && (at < 0 || port.out) {
        if (route[k] - bx).abs() < 0.01 && (route[k + 1] - by).abs() < 0.01 {
            at = k as isize;
        }
        k += 3;
    }
    if at < 0 {
        return f64::NAN;
    }
    let a = if vertical { 0 } else { 1 };
    let at = at as usize;
    let step: isize = if port.out { 3 } else { -3 };
    let mut next = at as isize + step;
    while next >= 0
        && (next as usize) < route.len()
        && (route[next as usize + a] - route[at + a]).abs() < IN_LINE
    {
        next += step;
    }
    if next < 0 || next as usize >= route.len() {
        return f64::NAN;
    }
    route[next as usize + a]
        - if vertical {
            bx_.x - bx_.w / 2.0
        } else {
            bx_.y - bx_.h / 2.0
        }
}

/// Sets the hints of the ports on the far side of level `q`'s group, and
/// whether two of them are out of order.
fn hint_level(c: &mut Compound, q: usize) -> bool {
    let level = &c.order[q];
    let vertical = is_vertical(level.dir);
    let end = opposite(start_side(level.dir));
    let mut seen: Vec<(f64, f64)> = Vec::new();
    let mut hints: Vec<(usize, f64)> = Vec::new();
    for (i, port) in level.ports.iter().enumerate() {
        if port.side != end {
            continue;
        }
        let hint = hint_of(c, level, port);
        if hint.is_nan() {
            continue;
        }
        hints.push((i, hint));
        seen.push((if vertical { port.px } else { port.py }, hint));
    }
    for (i, hint) in hints {
        c.order[q].ports[i].hint = hint;
    }
    seen.sort_by(|p, q| js_order(p.0 - q.0));
    seen.windows(2).any(|w| w[0].1 > w[1].1)
}

/// Sets the hints of every group's far ports from the routes; true where
/// some are out of order.
pub(crate) fn hint_ports(c: &mut Compound) -> bool {
    let mut again = false;
    for q in 0..c.order.len() {
        if c.order[q].id < 0 {
            continue;
        }
        if hint_level(c, q) {
            again = true;
        }
    }
    again
}
