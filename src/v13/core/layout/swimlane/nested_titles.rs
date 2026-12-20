//! `nestedTitles.ts`: each nested group's title goes in its top band, clear of the
//! routes and boxes there; room is cut above or beside it when the band is full.

use std::cmp::Ordering;

use super::helpers::nested_title_band;
use super::lane_fit::{follow_border, is_placed, span_of, Span};
use super::lanes::LaneModel;
use super::{jmax, jmin, js_sort, Axis, Data, Node, Rect};
use crate::grid::hash::{HashMap, HashSet};

const BESIDE: f64 = 10.0;
const ALONG: f64 = 4.0;
const FAR_INSET: f64 = 8.0;
const ABOVE: f64 = 1.0 / 3.0;
const EDGE: f64 = 0.01;
const AXIS_EPS: f64 = 0.5;

fn overlap(a: Span, b: Span) -> bool {
    a.lo < b.hi && b.lo < a.hi
}

/// A comparator's number as `Array.sort` reads it.
fn by_number(d: f64) -> Ordering {
    if d < 0.0 {
        Ordering::Less
    } else if d > 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

#[derive(Clone)]
struct Leg {
    x: Span,
    y: Span,
    level: bool,
    start: String,
    end: String,
}

struct Ctx<'a> {
    data: &'a mut Data,
    by_id: HashMap<String, usize>,
    lanes: LaneModel,
    boxes: Vec<usize>,
    legs: Option<Vec<Leg>>,
}

fn cut_title(r: Option<Rect>, is_lane: bool, axis: Axis, at: f64, by: f64) -> Option<Rect> {
    let r = r?;
    let splits = r.lo(axis) < at;
    if r.hi(axis) <= at || (splits && !is_lane && axis == Axis::X) {
        return Some(r);
    }
    let mut next = r;
    next.set_lo(axis, r.lo(axis) + if splits && is_lane { 0.0 } else { by });
    next.set_hi(axis, r.hi(axis) + by);
    Some(next)
}

impl Ctx<'_> {
    fn cut(&mut self, axis: Axis, at: f64, by: f64) {
        for n in self.data.nodes.iter_mut() {
            let s = span_of(n, axis);
            if s.hi <= at {
                continue;
            }
            let grow = if s.lo < at { by } else { 0.0 };
            n.set_size(axis, Some(s.hi - s.lo + grow));
            n.set_at(axis, Some((s.lo + s.hi + grow) / 2.0 + by - grow));
            n.group_title_rect =
                cut_title(n.group_title_rect, self.lanes.is_lane(&n.id), axis, at, by);
        }
        for e in self.data.edges.iter_mut() {
            for p in e.points.iter_mut().flatten() {
                if p.get(axis) >= at {
                    p.set(axis, p.get(axis) + by);
                }
            }
        }
        self.legs = None;
    }

    fn cut_line(&self, axis: Axis, from: f64, sign: f64) -> f64 {
        let mut spans: Vec<Span> = self
            .boxes
            .iter()
            .map(|&i| span_of(&self.data.nodes[i], axis))
            .collect();
        js_sort(&mut spans, |a, b| {
            by_number(if sign > 0.0 { a.lo - b.lo } else { b.hi - a.hi })
        });
        let mut line = from;
        for s in spans {
            if sign > 0.0 {
                if s.lo >= line {
                    break;
                }
                if s.hi > line {
                    line = s.hi + EDGE;
                }
            } else {
                if s.hi <= line {
                    break;
                }
                if s.lo < line {
                    line = s.lo - EDGE;
                }
            }
        }
        line
    }

    fn legs(&mut self) -> &[Leg] {
        if self.legs.is_none() {
            let between = |a: f64, b: f64| Span {
                lo: jmin(a, b),
                hi: jmax(a, b),
            };
            let mut legs = Vec::new();
            for e in &self.data.edges {
                if e.is_layout_only {
                    continue;
                }
                let p = e.pts();
                for i in 1..p.len() {
                    let (a, b) = (p[i - 1], p[i]);
                    let x = between(a.x, b.x);
                    let y = between(a.y, b.y);
                    legs.push(Leg {
                        x,
                        y,
                        level: y.hi - y.lo < AXIS_EPS && x.hi - x.lo >= AXIS_EPS,
                        start: e.start.clone(),
                        end: e.end.clone(),
                    });
                }
            }
            self.legs = Some(legs);
        }
        self.legs.as_deref().expect("built above")
    }

    /// `blockers`: (spans across, tops of the level legs).
    fn blockers(&mut self, group: usize, t: &Rect) -> (Vec<Span>, Vec<f64>) {
        let band = Span {
            lo: t.top - ALONG,
            hi: t.bottom + ALONG,
        };
        let inside = span_of(&self.data.nodes[group], Axis::X);
        let routes: Vec<(Span, Span, bool)> = self
            .legs()
            .iter()
            .map(|l| {
                (
                    Span {
                        lo: l.x.lo - BESIDE,
                        hi: l.x.hi + BESIDE,
                    },
                    l.y,
                    l.level,
                )
            })
            .filter(|(x, y, _)| y.lo < band.hi && y.hi > band.lo && overlap(*x, inside))
            .collect();
        let boxes = self
            .boxes
            .iter()
            .map(|&i| {
                (
                    span_of(&self.data.nodes[i], Axis::X),
                    span_of(&self.data.nodes[i], Axis::Y),
                )
            })
            .filter(|(x, y)| overlap(*y, band) && overlap(*x, inside));
        let mut spans: Vec<Span> = routes
            .iter()
            .map(|r| r.0)
            .chain(boxes.map(|b| b.0))
            .collect();
        js_sort(&mut spans, |a, b| by_number(a.lo - b.lo));
        let along = routes.iter().filter(|r| r.2).map(|r| r.1.hi).collect();
        (spans, along)
    }

    fn nested_chain(&self, group: usize) -> Vec<usize> {
        let mut chain: Vec<usize> = Vec::new();
        let mut g = Some(group);
        while let Some(gi) = g {
            let Some(parent) = self.data.nodes[gi].parent_id.as_deref() else {
                break;
            };
            if chain.contains(&gi) {
                break;
            }
            chain.push(gi);
            g = self.by_id.get(parent).copied();
        }
        chain
    }

    fn in_group(&self, root: &str, id: &str) -> bool {
        let mut seen: HashSet<&str> = HashSet::default();
        let mut p = Some(id);
        while let Some(cur) = p {
            if seen.contains(cur) {
                break;
            }
            if cur == root {
                return true;
            }
            seen.insert(cur);
            p = self
                .by_id
                .get(cur)
                .and_then(|&i| self.data.nodes[i].parent_id.as_deref());
        }
        false
    }

    fn border_of(&self, n: usize, far: bool) -> f64 {
        let s = span_of(&self.data.nodes[n], Axis::X);
        if far {
            s.hi
        } else {
            s.lo
        }
    }

    fn grown_groups(&self, chain: &[usize], need: f64, at: f64, far: bool) -> Vec<(usize, f64)> {
        let sign = if far { 1.0 } else { -1.0 };
        let mut grown = Vec::new();
        let mut to = self.border_of(chain[0], far) + sign * need;
        for &g in chain {
            let border = self.border_of(g, far);
            if !grown.is_empty() {
                let pad =
                    self.data.nodes[g]
                        .padding_box
                        .map_or(0.0, |p| if far { p.right } else { p.left });
                to += sign * pad;
            }
            if sign * (border - at) > 0.0 || sign * (border - to) >= 0.0 {
                break;
            }
            grown.push((g, to));
        }
        grown
    }

    fn route_blocks_strip(
        &mut self,
        strip: Span,
        rows: Span,
        band: Span,
        outer: usize,
        grown: &[(usize, f64)],
    ) -> bool {
        let outer_id = self.data.nodes[outer].id.clone();
        let grown_ids: Vec<String> = grown
            .iter()
            .map(|&(g, _)| self.data.nodes[g].id.clone())
            .collect();
        let legs = self.legs().to_vec();
        legs.iter().any(|l| {
            if !overlap(l.x, strip) || !overlap(l.y, rows) {
                return false;
            }
            if !l.level {
                return true;
            }
            if !self.in_group(&outer_id, &l.start) && !self.in_group(&outer_id, &l.end) {
                return true;
            }
            overlap(l.y, band) && !grown_ids.iter().any(|g| *g == l.start || *g == l.end)
        })
    }

    fn leaves_lane(&self, group: usize, at: f64, far: bool) -> bool {
        let Some(lane) = self
            .lanes
            .lane_id_of(&self.data.nodes[group].id)
            .and_then(|id| self.by_id.get(id))
        else {
            return false;
        };
        is_placed(&self.data.nodes[*lane])
            && (if far { 1.0 } else { -1.0 }) * (self.border_of(*lane, far) - at) <= 0.0
    }

    /// `sideRoom`: (at, by, grown groups, far).
    fn side_room(
        &mut self,
        group: usize,
        need: f64,
        far: bool,
        band: Span,
    ) -> Option<(f64, f64, Vec<(usize, f64)>, bool)> {
        if need <= 0.0 {
            return None;
        }
        let sign = if far { 1.0 } else { -1.0 };
        let border = self.border_of(group, far);
        let start = border - sign * EDGE;
        let at = self.cut_line(Axis::X, start, sign);
        if at == start {
            return Some((at, need, Vec::new(), far));
        }
        if self.leaves_lane(group, at, far) {
            return None;
        }
        let chain = self.nested_chain(group);
        let grown = self.grown_groups(&chain, need, at, far);
        let &(outer, outer_to) = grown.last()?;
        let strip = Span {
            lo: jmin(at, start),
            hi: jmax(at, start),
        };
        let rows = span_of(&self.data.nodes[outer], Axis::Y);
        let node_taken = self.data.nodes.iter().enumerate().any(|(i, n)| {
            is_placed(n)
                && !self.lanes.is_lane(&n.id)
                && !chain.contains(&i)
                && sign * (self.border_of(i, far) - border) > 0.0
                && overlap(span_of(n, Axis::X), strip)
                && overlap(span_of(n, Axis::Y), rows)
        });
        if node_taken || self.route_blocks_strip(strip, rows, band, outer, &grown) {
            return None;
        }
        Some((
            at,
            jmax(0.0, sign * (outer_to - at) + FAR_INSET),
            grown,
            far,
        ))
    }

    fn open_beside(&mut self, group: usize, spans: &[Span], room: Span, w: f64, band: Span) {
        let last = spans.iter().fold(room.lo, |m, s| jmax(m, s.hi));
        let first = spans.iter().fold(f64::INFINITY, |m, s| jmin(m, s.lo));
        let blocked = room.lo + w > first;
        let far_need = (if blocked { last } else { room.lo }) + w - room.hi;
        let near_need = if spans.is_empty() || blocked {
            room.lo + w - jmin(first, room.hi)
        } else {
            0.0
        };
        let far = self.side_room(group, far_need, true, band);
        let near = self.side_room(group, near_need, false, band);
        let side = match (far, near) {
            (Some(a), Some(b)) => Some(if a.1 <= b.1 { a } else { b }),
            (a, b) => a.or(b),
        };
        let Some((at, by, grown, far)) = side else {
            return;
        };
        if by > 0.0 {
            self.cut(Axis::X, at, by);
        }
        for &(g, to) in &grown {
            let s = span_of(&self.data.nodes[g], Axis::X);
            let (lo, hi, old, next) = if far {
                (s.lo, to, s.hi, to)
            } else {
                (to + by, s.hi, s.lo, to + by)
            };
            let n = &mut self.data.nodes[g];
            n.x = Some((lo + hi) / 2.0);
            n.width = Some(hi - lo);
            let id = n.id.clone();
            follow_border(&mut self.data.edges, &id, Axis::X, old, next);
        }
        if !grown.is_empty() {
            self.legs = None;
        }
    }

    fn room(&self, g: usize) -> Span {
        let n = &self.data.nodes[g];
        let s = span_of(n, Axis::X);
        Span {
            lo: s.lo + n.padding_box.map_or(0.0, |p| p.left),
            hi: s.hi - FAR_INSET,
        }
    }

    /// `look`: (spans, along, fitting left).
    fn look(&mut self, g: usize, t: &Rect, width: f64) -> (Vec<Span>, Vec<f64>, Option<f64>) {
        let (spans, along) = self.blockers(g, t);
        let room = self.room(g);
        // `firstFit`.
        let mut x = room.lo;
        for s in &spans {
            if s.lo >= x + width {
                break;
            }
            x = jmax(x, s.hi);
        }
        let fit = (x + width <= room.hi).then_some(x);
        (spans, along, fit)
    }

    fn place_title(&mut self, g: usize, width: f64, height: f64) {
        let at = |left: f64, top: f64| Rect {
            left,
            right: left + width,
            top,
            bottom: top + height,
        };
        let band_top = span_of(&self.data.nodes[g], Axis::Y).lo
            + (nested_title_band(&self.data.nodes[g]) - height) * ABOVE;
        let mut title = at(self.room(g).lo, band_top);
        let mut place = self.look(g, &title, width);
        if place.2.is_none() && !place.1.is_empty() {
            // `openAbove`.
            let members =
                span_of(&self.data.nodes[g], Axis::Y).lo + nested_title_band(&self.data.nodes[g]);
            let top_of_along = place.1.iter().fold(f64::NEG_INFINITY, |m, &v| jmax(m, v));
            let line = self.cut_line(Axis::Y, top_of_along + EDGE, 1.0);
            let by = if line > members {
                0.0
            } else {
                let by = line + ALONG - title.top;
                self.cut(Axis::Y, line, by);
                by
            };
            title = at(title.left, title.top + by);
            place = self.look(g, &title, width);
        }
        if place.2.is_none() {
            let band = Span {
                lo: title.top - ALONG,
                hi: title.bottom + ALONG,
            };
            let room = self.room(g);
            self.open_beside(g, &place.0, room, width, band);
            place = self.look(g, &title, width);
        }
        let left = place.2.unwrap_or_else(|| self.room(g).lo);
        self.data.nodes[g].group_title_rect = Some(at(left, title.top));
    }
}

/// `placeNestedTitles`.
pub(crate) fn place_nested_titles(data: &mut Data) {
    let mut by_id = HashMap::with_capacity_and_hasher(data.nodes.len(), Default::default());
    for (i, n) in data.nodes.iter().enumerate() {
        by_id.insert(n.id.clone(), i);
    }
    let lanes = LaneModel::new(&data.nodes);
    let boxes = (0..data.nodes.len())
        .filter(|&i| !data.nodes[i].is_group && is_placed(&data.nodes[i]))
        .collect();
    let mut ctx = Ctx {
        data,
        by_id,
        lanes,
        boxes,
        legs: None,
    };
    let wanted = |n: &Node| {
        n.is_group
            && n.parent_id.as_deref().is_some_and(|p| !p.is_empty())
            && n.title_size.map_or(0.0, |s| s.width) > 0.0
            && is_placed(n)
    };
    let mut groups: Vec<(usize, usize)> = (0..ctx.data.nodes.len())
        .filter(|&i| wanted(&ctx.data.nodes[i]))
        .map(|i| (i, ctx.nested_chain(i).len()))
        .collect();
    js_sort(&mut groups, |a, b| a.1.cmp(&b.1));
    for (g, _) in groups {
        let size = ctx.data.nodes[g].title_size.expect("filtered above");
        ctx.place_title(g, size.width, size.height);
    }
}
