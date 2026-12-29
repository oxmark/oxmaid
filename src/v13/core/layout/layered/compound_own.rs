//! Ports `packages/core/src/layout/layered/compound-own.ts` (Mermaid
//! 13.0.0): the edges between a group and its own member (#198, #415), the
//! band their labels sit in, and the helpers that place them.

use super::compound::{CEdge, CNode, Compound, Level, TOP};
use super::grid::{free_top, own_line_inset};
use super::layered::{jmax, js_order, LNode};

/// The left end of a run `w` long from `start` on, `gap` clear of every
/// line at `xs`.
pub(crate) fn clear_of(start: f64, w: f64, xs: &[f64], gap: f64) -> f64 {
    let mut sorted = xs.to_vec();
    sorted.sort_by(|p, q| js_order(p - q));
    let mut at = start;
    for x in sorted {
        if x > at - gap && x < at + w + gap {
            at = x + gap;
        }
    }
    at
}

/// Where the routes run straight down (or up) through the rows from `y0`
/// to `y1`.
pub(crate) fn verticals_across(edges: &[CEdge], y0: f64, y1: f64) -> Vec<f64> {
    let mut xs = Vec::new();
    for e in edges {
        let r = &e.route;
        let mut k = 3;
        while k + 1 < r.len() {
            if (r[k] - r[k - 3]).abs() <= 1e-6 {
                let lo = r[k + 1].min(r[k - 2]);
                let hi = r[k + 1].max(r[k - 2]);
                if lo < y1 - 1e-6 && hi > y0 + 1e-6 {
                    xs.push(r[k]);
                }
            }
            k += 3;
        }
    }
    xs
}

/// Whether `e`'s source end (`out`) or target end lies inside group `item`
/// rather than on it.
#[inline]
pub(crate) fn endpoint_below(item: usize, e: &CEdge, out: bool) -> bool {
    (if out { e.src } else { e.dst }) != item
}

/// An edge between a group and one of its own members that runs down from
/// the group's top into the member's top (#198): on the grid every one, in px the labelled ones.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OwnEdge {
    pub ei: usize,
    pub group: usize,
    pub member: usize,
    /// Whether the group is the edge's source.
    pub from_group: bool,
    /// The line's across-flow offset from its member's middle.
    pub offset: f64,
}

/// The edges between a group and its own member (`stray`), in that order.
fn own_edges_of(
    stray: &[usize],
    edges: &[CEdge],
    depth: &[i32],
    grid: bool,
    pitch: f64,
) -> Vec<OwnEdge> {
    let mut out: Vec<OwnEdge> = Vec::with_capacity(stray.len());
    // Member → indices in `out`, in insertion order.
    let mut by_member: Vec<(usize, Vec<usize>)> = Vec::new();
    for &ei in stray {
        let e = &edges[ei];
        let from_group = depth[e.src] < depth[e.dst];
        let (group, member) = if from_group {
            (e.src, e.dst)
        } else {
            (e.dst, e.src)
        };
        let i = out.len();
        out.push(OwnEdge {
            ei,
            group,
            member,
            from_group,
            offset: 0.0,
        });
        if grid {
            continue;
        }
        match by_member.iter_mut().find(|(m, _)| *m == member) {
            Some((_, lines)) => lines.push(i),
            None => by_member.push((member, vec![i])),
        }
    }
    for (_, lines) in &by_member {
        let len = lines.len() as f64;
        for (k, &i) in lines.iter().enumerate() {
            out[i].offset = (k as f64 - (len - 1.0) / 2.0) * pitch;
        }
    }
    out
}

/// What the band sizing of a level reads: its laid-out items, and `box_x`,
/// an item's x in the level's box.
pub(crate) struct BandLevel<'a> {
    pub nodes: &'a [CNode],
    pub edges: &'a [CEdge],
    pub level: &'a Level,
    pub lnodes: &'a [LNode],
    pub local: &'a [i32],
    pub box_x: &'a dyn Fn(&LNode) -> f64,
    pub grid: bool,
}

/// The height a band of `labelled` edges' labels adds below the group's top
/// padding.
pub(crate) fn own_band_height(labelled: &[&CEdge], top: f64, gap_y: f64, pad_top: f64) -> f64 {
    let mut height = 0.0;
    for e in labelled {
        height += e.label_h + gap_y;
    }
    jmax(0.0, top + height - pad_top)
}

/// The rightmost x in the box where a line of `own` may land on its
/// member's top.
pub(crate) fn rightmost_own_line(b: &BandLevel, own: &[OwnEdge]) -> f64 {
    let nodes = b.nodes;
    let c_grid = b.grid;
    let mut rightmost = f64::NEG_INFINITY;
    for o in own {
        let m = o.member;
        // The member's middle in the box: through the item of this level that holds it.
        let mut d = m;
        let mut x = 0.0;
        let mut steps = 0;
        while nodes[d].parent != b.level.id && steps <= nodes.len() {
            x += nodes[d].x - if d == m { 0.0 } else { nodes[d].w / 2.0 };
            d = nodes[d].parent as usize;
            steps += 1;
        }
        let dx = (b.box_x)(&b.lnodes[b.local[d] as usize]);
        let mid = if d == m {
            dx
        } else {
            dx - nodes[d].w / 2.0 + x
        };
        let line_x = if c_grid {
            mid + nodes[m].w / 2.0 - own_line_inset(nodes[m].w)
        } else {
            mid + o.offset
        };
        rightmost = jmax(rightmost, line_x);
    }
    rightmost
}

/// Where the lines into the level's members through its top border cross
/// the band.
pub(crate) fn top_border_crossings(b: &BandLevel, dummies: &[i32], c: &Compound) -> Vec<f64> {
    let mut crossing = Vec::new();
    for (i, port) in b.level.ports.iter().enumerate() {
        if port.side != TOP {
            continue;
        }
        let d = dummies[i];
        if d >= 0 {
            crossing.push((b.box_x)(&b.lnodes[d as usize]));
            continue;
        }
        let mut x = (b.box_x)(&b.lnodes[b.local[port.inner] as usize]);
        let item = &b.nodes[port.inner];
        if item.is_group && endpoint_below(port.inner, &b.edges[port.e], port.out) {
            let inner = c.order[c.level_of[port.inner]].port(port.e * 2 + usize::from(!port.out));
            x += inner.px - item.w / 2.0;
        }
        crossing.push(x);
    }
    crossing
}

/// Sets up the own-member edges: by group, with the gaps their labels keep.
pub(crate) fn set_up_own_edges(c: &mut Compound) {
    let m = c.m;
    c.own_edges = own_edges_of(&c.stray, &c.edges, &c.depth, c.opt.grid, m.port_pitch);
    for (i, own) in c.own_edges.iter().enumerate() {
        match c.own_by_group.iter_mut().find(|(g, _)| *g == own.group) {
            Some((_, list)) => list.push(i),
            None => c.own_by_group.push((own.group, vec![i])),
        }
    }
    (c.own_gap_x, c.own_gap_y) = if c.opt.grid {
        (0.5, 0.0)
    } else {
        (jmax(m.end_label_across, m.port_pitch / 2.0), m.loop_gap)
    };
}

/// Where the band starts below the group's top: on the grid the title is on the border row.
pub(crate) fn band_top(g: &CNode, grid: bool) -> f64 {
    if grid {
        1.0
    } else {
        g.pad_top
    }
}

/// Where a line that wants to end at `want` on the top of `member` ends, so
/// that it is not drawn on another line ending there (mermaid#8824).
fn free_across(want: f64, taken: &[f64], pitch: f64, member: &CNode) -> f64 {
    for step in [pitch, -pitch] {
        let mut x = want;
        while taken.iter().any(|&t| (t - x).abs() < pitch - 1e-6) {
            x += step;
        }
        if 2.0 * (x - member.x).abs() <= member.w - pitch {
            return x;
        }
    }
    want
}

/// Whether a vertical run at an offset from the group's centre touches its
/// top title.
pub(crate) fn under_top_title(group: &CNode, width: f64, offset: f64, clearance: f64) -> bool {
    let title = jmax(0.0, group.min_w - 2.0 * group.pad_x) / 2.0;
    let mid = group.title_side * (width / 2.0 - group.pad_x - title);
    !group.title_low && title > 0.0 && (offset - mid).abs() < title + clearance
}

/// The routes of the own-member edges: down from the group's top to the
/// member's top, ending where no other line ends.
pub(crate) fn place_own_edges(c: &mut Compound) {
    let pitch = c.m.port_pitch;
    let across = c.m.end_label_across;
    let mut taken: Vec<f64> = Vec::new();
    for k in 0..c.own_edges.len() {
        let OwnEdge {
            ei,
            group: g,
            member: m,
            from_group,
            offset,
        } = c.own_edges[k];
        let group = &c.nodes[g];
        let member = &c.nodes[m];
        let top = member.y - member.h / 2.0;
        if c.opt.grid {
            let x = free_top(member, &c.edges, pitch);
            let frame = group.y - group.h / 2.0 + 1.0;
            c.edges[ei].route = if from_group {
                vec![x, frame, 0.0, x, top, 0.0]
            } else {
                vec![x, top, 0.0, x, frame, 0.0]
            };
            continue;
        }
        // Where the other edges of the member end on its top.
        taken.clear();
        for (oi, o) in c.edges.iter().enumerate() {
            if oi == ei {
                continue;
            }
            let at = if o.dst == m {
                o.route.len().checked_sub(3)
            } else if o.src == m {
                Some(0)
            } else {
                None
            };
            let Some(at) = at else { continue };
            if at + 1 < o.route.len() && (o.route[at + 1] - top).abs() < 1e-6 {
                taken.push(o.route[at]);
            }
        }
        let x = free_across(member.x + offset, &taken, pitch, member);
        let mut frame = group.y - group.h / 2.0;
        if under_top_title(group, group.w, x - group.x, across) {
            frame += group.pad_top;
        }
        c.edges[ei].route = if from_group {
            vec![x, frame, 0.0, x, top, 0.0]
        } else {
            vec![x, top, 0.0, x, frame, 0.0]
        };
    }
}

/// The labels of the own-member edges: one a row in the band below the
/// group's title, right of all its such lines (#198).
pub(crate) fn place_own_labels(c: &mut Compound) {
    for gi in 0..c.own_by_group.len() {
        let g = c.own_by_group[gi].0;
        let group = &c.nodes[g];
        let mut rightmost_line = f64::NEG_INFINITY;
        for &o in &c.own_by_group[gi].1 {
            rightmost_line = jmax(rightmost_line, c.edges[c.own_edges[o].ei].route[0]);
        }
        let mut y = group.y - group.h / 2.0 + band_top(group, c.opt.grid);
        for oi in 0..c.own_by_group[gi].1.len() {
            let ei = c.own_edges[c.own_by_group[gi].1[oi]].ei;
            let (label_w, label_h) = (c.edges[ei].label_w, c.edges[ei].label_h);
            if label_w <= 0.0 {
                continue;
            }
            let crossing = verticals_across(&c.edges, y, y + label_h);
            let x = clear_of(
                rightmost_line + c.own_gap_x,
                label_w,
                &crossing,
                c.own_gap_x,
            ) + label_w / 2.0;
            let e = &mut c.edges[ei];
            e.label_x = x;
            e.label_y = y + label_h / 2.0;
            y += label_h + c.own_gap_y;
        }
    }
}
