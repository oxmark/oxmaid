//! `terminalReattach.ts`: a route end left off its node's border gets a leg onto it.

use super::{jmax, jmin, pt, Data, Node, Pt, Rect};
use crate::grid::hash::HashMap;

const ON: f64 = 0.5;
const CORNER: f64 = 4.0;

fn box_of(n: &Node) -> Rect {
    let (x, y) = (n.x.unwrap_or(0.0), n.y.unwrap_or(0.0));
    let (w, h) = (n.width.unwrap_or(0.0) / 2.0, n.height.unwrap_or(0.0) / 2.0);
    Rect {
        left: x - w,
        right: x + w,
        top: y - h,
        bottom: y + h,
    }
}

fn within(v: f64, lo: f64, hi: f64) -> bool {
    v >= lo - ON && v <= hi + ON
}

fn on_boundary(p: Pt, b: &Rect) -> bool {
    let in_x = within(p.x, b.left, b.right);
    let in_y = within(p.y, b.top, b.bottom);
    let on_x = (p.x - b.left).abs() <= ON || (p.x - b.right).abs() <= ON;
    let on_y = (p.y - b.top).abs() <= ON || (p.y - b.bottom).abs() <= ON;
    (on_x && in_y) || (on_y && in_x)
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if lo > hi {
        (lo + hi) / 2.0
    } else {
        jmin(hi, jmax(lo, v))
    }
}

fn reattach(route: &[Pt], b: &Rect) -> Option<Vec<Pt>> {
    let p = route[0];
    let q = route.iter().copied().find(|r| r.x != p.x || r.y != p.y);
    let in_x = within(p.x, b.left, b.right);
    let in_y = within(p.y, b.top, b.bottom);
    if in_x && in_y {
        return None;
    }
    let with_head = |head: Pt, skip_first: bool| {
        let mut out = vec![head];
        out.extend_from_slice(&route[usize::from(skip_first)..]);
        out
    };
    if in_x {
        let above = p.y < b.top;
        let side = if above { b.top } else { b.bottom };
        let away = q.is_some_and(|q| if above { q.y <= p.y } else { q.y >= p.y });
        let skip = q.is_some_and(|q| away && (q.x - p.x).abs() <= ON);
        return Some(with_head(pt(p.x, side), skip));
    }
    if in_y {
        let before = p.x < b.left;
        let side = if before { b.left } else { b.right };
        let away = q.is_some_and(|q| if before { q.x <= p.x } else { q.x >= p.x });
        let skip = q.is_some_and(|q| away && (q.y - p.y).abs() <= ON);
        return Some(with_head(pt(side, p.y), skip));
    }
    let x = clamp(p.x, b.left + CORNER, b.right - CORNER);
    let side = if p.y < b.top { b.top } else { b.bottom };
    let mut out = vec![pt(x, side), pt(x, p.y)];
    out.extend_from_slice(route);
    Some(out)
}

/// `reattachTerminals`.
pub(crate) fn reattach_terminals(data: &mut Data) {
    let mut by_id: HashMap<&str, usize> =
        HashMap::with_capacity_and_hasher(data.nodes.len(), Default::default());
    for (i, n) in data.nodes.iter().enumerate() {
        by_id.insert(n.id.as_str(), i);
    }
    for e in data.edges.iter_mut() {
        let (Some(&s), Some(&d)) = (by_id.get(e.start.as_str()), by_id.get(e.end.as_str())) else {
            continue;
        };
        let Some(pts) = &e.points else { continue };
        if e.is_layout_only || pts.len() < 2 {
            continue;
        }
        let (sb, db) = (box_of(&data.nodes[s]), box_of(&data.nodes[d]));
        let mut route: Option<Vec<Pt>> = None;
        if !on_boundary(pts[0], &sb) {
            route = reattach(pts, &sb);
        }
        let cur = route.as_deref().unwrap_or(pts);
        if !on_boundary(cur[cur.len() - 1], &db) {
            let mut rev = cur.to_vec();
            rev.reverse();
            if let Some(mut back) = reattach(&rev, &db) {
                back.reverse();
                route = Some(back);
            }
        }
        if let Some(r) = route {
            e.points = Some(r);
        }
    }
}
