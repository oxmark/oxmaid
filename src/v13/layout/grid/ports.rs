//! Ports `packages/layout-grid/src/ports.ts` (Mermaid 13.0.0): where a route may leave or reach
//! a box, on any of its four sides, at any lattice line that crosses the side clear of its
//! corners, each place with a price.

use super::edges::Rect;
use super::lattice::{crossing_on, lower_bound, Lattice};
use super::lines::{APART, CORNER, SLOT};
use super::search::Port;
use crate::v13::core::layout::types::Side;
use crate::v13::core::svg::escape::js_min;

/// `PRICE`: what a port pays for, in px of route length.
mod price {
    pub const OFF: f64 = 0.5;
    pub const NEAR: f64 = 60.0;
    pub const TAKEN: f64 = 300.0;
    pub const TITLE: f64 = 200.0;
}

/// `Taken`: a port an edge has taken on a box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Taken {
    pub side: Side,
    /// Where on the side: x on top and bottom, y on left and right.
    pub at: f64,
    /// The two boxes the edge joins, so parallel edges know each other.
    pub pair: (usize, usize),
}

/// `End`: one end of an edge.
pub(crate) struct End<'a> {
    pub r: Rect,
    /// The route runs inside the box: the box is a group around the other end.
    pub inside: bool,
    /// Where the edge wants its port.
    pub want: (f64, f64),
    pub pair: (usize, usize),
    pub taken: &'a [Taken],
    /// The box's title, when it is a group with one.
    pub title: Option<Rect>,
}

/// `SIDES`: the four sides in the order ports are listed, with the direction that leaves each.
pub(crate) const SIDES: [Side; 4] = [Side::Right, Side::Bottom, Side::Left, Side::Top];

/// `crowding`.
fn crowding(end: &End<'_>, side: Side, at: f64) -> f64 {
    let mut c: f64 = 0.0;
    for t in end.taken {
        if t.side != side {
            continue;
        }
        let d = (t.at - at).abs();
        if d < 0.5 {
            c = c.max(price::TAKEN);
        } else if d < (if t.pair == end.pair { SLOT } else { APART }) - 0.5 {
            c = c.max(price::NEAR);
        }
    }
    c
}

/// `atTitle`: whether a port at `at` on `side` of a group points at its title.
fn at_title(end: &End<'_>, side: Side, at: f64) -> bool {
    let Some(t) = end.title else { return false };
    if matches!(side, Side::Left | Side::Right) {
        return false;
    }
    let low = t.y0 - end.r.y0 > end.r.y1 - t.y1;
    (side == Side::Bottom) == low && at >= t.x0 && at <= t.x1
}

/// `portsOf`: the ports of `end`, `leaving` for the source.
pub(crate) fn ports_of(l: &Lattice, end: &End<'_>, leaving: bool, out: &mut Vec<Port>) {
    for (outward, &side) in SIDES.iter().enumerate() {
        let dir = if leaving != end.inside {
            outward
        } else {
            outward ^ 2
        };
        side_ports(l, end, side, dir, leaving, out);
    }
}

/// `sidePorts`: the ports on one `side` of `end`, for a route that runs in direction `dir`.
fn side_ports(
    l: &Lattice,
    end: &End<'_>,
    side: Side,
    dir: usize,
    leaving: bool,
    out: &mut Vec<Port>,
) {
    let b = &end.r;
    let level = matches!(side, Side::Top | Side::Bottom);
    let (index, lo, hi) = if level {
        (&l.columns, b.x0, b.x1)
    } else {
        (&l.rows, b.y0, b.y1)
    };
    let place = match side {
        Side::Left => b.x0,
        Side::Right => b.x1,
        Side::Top => b.y0,
        Side::Bottom => b.y1,
    };
    let clear = js_min(CORNER, (hi - lo) / 2.0);
    let want = if level { end.want.0 } else { end.want.1 };
    let mut k = lower_bound(&index.at, lo + clear - 1e-9);
    while k < index.at.len() {
        let at = index.at[k];
        if at > hi - clear + 1e-9 {
            break;
        }
        let v = crossing_on(l, if level { 1 } else { 0 }, k, place);
        k += 1;
        if v < 0 {
            continue;
        }
        let v = v as usize;
        if l.next[v * 4 + if leaving { dir } else { dir ^ 2 }] < 0 {
            continue;
        }
        let title = if at_title(end, side, at) {
            price::TITLE
        } else {
            0.0
        };
        out.push(Port {
            at: v,
            dir,
            cost: price::OFF * (at - want).abs() + crowding(end, side, at) + title,
        });
    }
}

/// `sideOf`: the side of `end`'s box that a route running in direction `dir` there leaves or
/// reaches.
pub(crate) fn side_of(inside: bool, dir: usize, leaving: bool) -> Side {
    SIDES[if leaving != inside { dir } else { dir ^ 2 }]
}
