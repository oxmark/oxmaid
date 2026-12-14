//! `nudgeSharedInteriorSubpaths` (`direction/sharedTrackNudging.ts`): an
//! interior stretch of a link that runs on (or next to) another link's track
//! moves onto a parallel track of its own.

use super::crossings::strictly_cross;
use super::endpoints::node_rect;
use super::geometry::{dedupe, is_horizontal, is_vertical, overlap_length, Seg, EPS};
use super::siblings::{segment_hits_any_rect, Info};
use super::{map_order, pt, Bounds, LEdge, Layout, Pt};

const MIN_SHARED: f64 = 8.0;
const TRACK_SHIFT: f64 = 7.0;
const MIN_TRACK_GAP: f64 = TRACK_SHIFT;
const SOURCE_DETOUR_STUB: f64 = 20.0;
const BUFFER: f64 = 2.0;
const MAX_ITERATIONS: usize = 12;
const SHIFTS: [f64; 6] = [
    -TRACK_SHIFT,
    TRACK_SHIFT,
    -2.0 * TRACK_SHIFT,
    2.0 * TRACK_SHIFT,
    -3.0 * TRACK_SHIFT,
    3.0 * TRACK_SHIFT,
];

/// An orthogonal segment of a link: the link, the index of its first point,
/// and whether it is interior (neither the first nor the last).
#[derive(Clone, Copy)]
struct Segment {
    edge: usize,
    index: usize,
    seg: Seg,
    interior: bool,
}

fn segments_for(edge: usize, points: &[Pt]) -> Vec<Segment> {
    (0..points.len().saturating_sub(1))
        .filter_map(|i| {
            let (a, b) = (points[i], points[i + 1]);
            let horizontal = is_horizontal(a, b, EPS);
            let vertical = is_vertical(a, b, EPS);
            (horizontal || vertical).then_some(Segment {
                edge,
                index: i,
                seg: Seg {
                    a,
                    b,
                    horizontal,
                    vertical,
                },
                interior: i >= 1 && i + 3 <= points.len(),
            })
        })
        .collect()
}

fn crowded(a: &Seg, b: &Seg) -> bool {
    if a.horizontal && b.horizontal {
        return overlap_length(a.a.x, a.b.x, b.a.x, b.b.x) >= MIN_SHARED
            && (a.a.y - b.a.y).abs() < MIN_TRACK_GAP;
    }
    if a.vertical && b.vertical {
        return overlap_length(a.a.y, a.b.y, b.a.y, b.b.y) >= MIN_SHARED
            && (a.a.x - b.a.x).abs() < MIN_TRACK_GAP;
    }
    false
}

struct Ctx {
    real: Vec<Info>,
    labels: Vec<Info>,
}

impl Ctx {
    fn safe(&self, layout: &Layout, edge: usize, candidate: &[Pt]) -> bool {
        let segs = segments_for(edge, candidate);
        if segs.len() + 1 != candidate.len() {
            return false;
        }
        let e = &layout.edges[edge];
        let ids: Vec<&str> = [e.start.as_str(), e.end.as_str()]
            .into_iter()
            .filter(|id| !id.is_empty())
            .collect();
        let own: Vec<&str> = e.label_node_id.as_deref().into_iter().collect();
        if segs.iter().any(|s| {
            segment_hits_any_rect(s.seg.a, s.seg.b, &self.real, &ids, -BUFFER)
                || segment_hits_any_rect(s.seg.a, s.seg.b, &self.labels, &own, -BUFFER)
        }) {
            return false;
        }
        for (k, other) in layout.edges.iter().enumerate() {
            if k == edge || other.is_layout_only {
                continue;
            }
            let Some(points) = other.points.as_ref().filter(|p| p.len() >= 2) else {
                continue;
            };
            let others = segments_for(k, &dedupe(points, EPS));
            for c in &segs {
                for o in &others {
                    if crowded(&c.seg, &o.seg)
                        || strictly_cross(c.seg.a, c.seg.b, o.seg.a, o.seg.b, EPS)
                    {
                        return false;
                    }
                }
            }
        }
        true
    }
}

fn edge_points(e: &LEdge) -> Vec<Pt> {
    dedupe(e.points.as_deref().unwrap_or(&[]), EPS)
}

fn shifted(e: &LEdge, s: &Segment, shift: f64) -> Option<Vec<Pt>> {
    let mut c = edge_points(e);
    if c.len() < 4 || s.index + 1 >= c.len() {
        return None;
    }
    if s.seg.horizontal {
        c[s.index].y += shift;
        c[s.index + 1].y += shift;
    } else if s.seg.vertical {
        c[s.index].x += shift;
        c[s.index + 1].x += shift;
    } else {
        return None;
    }
    (segments_for(s.edge, &c).len() + 1 == c.len()).then_some(c)
}

/// The source end moved onto its own stub and rail.
fn source_detour(layout: &Layout, s: &Segment, shift: f64) -> Option<Vec<Pt>> {
    let e = &layout.edges[s.edge];
    let points = edge_points(e);
    if points.len() != 4 || s.index != 1 {
        return None;
    }
    let index = layout.index();
    let node = |id: &str| {
        if id.is_empty() {
            return None;
        }
        let n = &layout.nodes[*index.get(id)?];
        let r: Bounds = node_rect(n)?;
        let c = pt(
            n.x.unwrap_or((r.left + r.right) / 2.0),
            n.y.unwrap_or((r.top + r.bottom) / 2.0),
        );
        Some((c, r))
    };
    let (sc, sr) = node(&e.start)?;
    let (tc, _) = node(&e.end)?;
    let tail = &points[s.index + 2..];
    if tail.is_empty() {
        return None;
    }
    let mut route = if s.seg.vertical {
        let below = tc.y >= sc.y;
        let port = if below { sr.bottom } else { sr.top };
        let stub = port
            + if below {
                SOURCE_DETOUR_STUB
            } else {
                -SOURCE_DETOUR_STUB
            };
        if (below && s.seg.b.y <= stub + EPS) || (!below && s.seg.b.y >= stub - EPS) {
            return None;
        }
        let rail = s.seg.a.x + shift;
        vec![
            pt(sc.x, port),
            pt(sc.x, stub),
            pt(rail, stub),
            pt(rail, s.seg.b.y),
        ]
    } else if s.seg.horizontal {
        let right = tc.x >= sc.x;
        let port = if right { sr.right } else { sr.left };
        let stub = port
            + if right {
                SOURCE_DETOUR_STUB
            } else {
                -SOURCE_DETOUR_STUB
            };
        if (right && s.seg.b.x <= stub + EPS) || (!right && s.seg.b.x >= stub - EPS) {
            return None;
        }
        let rail = s.seg.a.y + shift;
        vec![
            pt(port, sc.y),
            pt(stub, sc.y),
            pt(stub, rail),
            pt(s.seg.b.x, rail),
        ]
    } else {
        return None;
    };
    route.extend_from_slice(tail);
    Some(dedupe(&route, EPS))
}

pub(super) fn nudge_shared_interior_subpaths(layout: &mut Layout) {
    let mut ctx = Ctx {
        real: Vec::new(),
        labels: Vec::new(),
    };
    for i in map_order(layout) {
        let n = &layout.nodes[i];
        if n.is_group {
            continue;
        }
        let Some(rect) = node_rect(n) else { continue };
        let info = Info {
            id: n.id.clone(),
            cx: n.x.unwrap_or(0.0),
            cy: n.y.unwrap_or(0.0),
            rect,
        };
        if n.is_edge_label {
            ctx.labels.push(info);
        } else {
            ctx.real.push(info);
        }
    }
    for _ in 0..MAX_ITERATIONS {
        let segments: Vec<Segment> = layout
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.is_layout_only && e.points.as_ref().is_some_and(|p| p.len() >= 2))
            .flat_map(|(k, e)| segments_for(k, &edge_points(e)))
            .collect();
        let mut fix: Option<(usize, Vec<Pt>)> = None;
        'search: for i in 0..segments.len() {
            for j in i + 1..segments.len() {
                let (first, second) = (&segments[i], &segments[j]);
                if first.edge == second.edge || !crowded(&first.seg, &second.seg) {
                    continue;
                }
                for s in [first, second].into_iter().filter(|s| s.interior) {
                    for shift in SHIFTS {
                        if let Some(c) = shifted(&layout.edges[s.edge], s, shift)
                            .filter(|c| ctx.safe(layout, s.edge, c))
                        {
                            fix = Some((s.edge, c));
                            break 'search;
                        }
                        if let Some(c) =
                            source_detour(layout, s, shift).filter(|c| ctx.safe(layout, s.edge, c))
                        {
                            fix = Some((s.edge, c));
                            break 'search;
                        }
                    }
                }
            }
        }
        let Some((k, points)) = fix else { return };
        layout.edges[k].points = Some(points);
    }
}
