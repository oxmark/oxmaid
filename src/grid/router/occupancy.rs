//! `routerOccupancy.ts`: committed route segments per container, so later
//! routes keep `EDGE_CLEARANCE_PX` away from other edges' corridors.

use super::constraint::{nonterminal_segments, nonterminal_segments_into, OSeg};
use super::geom::{js_max, js_min, num_key, ord};
use super::topology::EDGE_CLEARANCE_PX;
use super::types::Point;
use crate::grid::hash::HashMap;

#[inline]
fn segments_too_close(candidate: &OSeg, committed: &OSeg) -> bool {
    if candidate.h != committed.h {
        return false;
    }
    let bounds = |s: &OSeg| {
        if candidate.h {
            (js_min(s.a.x, s.b.x), js_max(s.a.x, s.b.x))
        } else {
            (js_min(s.a.y, s.b.y), js_max(s.a.y, s.b.y))
        }
    };
    let (cl, ch) = bounds(candidate);
    let (ol, oh) = bounds(committed);
    let overlap = js_min(ch, oh) - js_max(cl, ol);
    let separation = if candidate.h {
        (candidate.a.y - committed.a.y).abs()
    } else {
        (candidate.a.x - committed.a.x).abs()
    };
    overlap > 0.0 && separation < EDGE_CLEARANCE_PX
}

struct Line {
    coordinate: f64,
    segments: Vec<(OSeg, u32)>,
}

#[derive(Default)]
struct Lines {
    index: HashMap<u64, usize>,
    lines: Vec<Line>,
    /// Line indices sorted by coordinate; rebuilt lazily.
    sorted: Option<Vec<usize>>,
}

/// `RouteOccupancyIndex`. Pair keys are interned numbers.
#[derive(Default)]
pub(crate) struct RouteOccupancyIndex {
    lines: [Lines; 2],
    /// (orientation H = 0, line index)
    log: Vec<(u8, usize)>,
    scratch: Vec<OSeg>,
}

impl RouteOccupancyIndex {
    pub(crate) fn size(&self) -> usize {
        self.log.len()
    }

    pub(crate) fn add(&mut self, route: &[Point], pair: u32) {
        for segment in nonterminal_segments(route) {
            let o = if segment.h { 0 } else { 1 };
            let coordinate = if segment.h { segment.a.y } else { segment.a.x };
            let lines = &mut self.lines[o];
            let key = num_key(coordinate);
            let li = match lines.index.get(&key) {
                Some(&li) => li,
                None => {
                    lines.lines.push(Line {
                        coordinate,
                        segments: Vec::new(),
                    });
                    let li = lines.lines.len() - 1;
                    lines.index.insert(key, li);
                    lines.sorted = None;
                    li
                }
            };
            lines.lines[li].segments.push((segment, pair));
            self.log.push((o as u8, li));
        }
    }

    pub(crate) fn truncate(&mut self, size: usize) {
        while self.log.len() > size {
            let (o, li) = self.log.pop().unwrap();
            self.lines[o as usize].lines[li].segments.pop();
        }
    }

    /// `conflictsWithRoute`.
    pub(crate) fn conflicts_with_route(&mut self, route: &[Point], pair: u32) -> bool {
        let mut segments = std::mem::take(&mut self.scratch);
        segments.clear();
        nonterminal_segments_into(route, &mut segments);
        let result = segments.iter().any(|s| self.conflicts(s, pair));
        self.scratch = segments;
        result
    }

    /// `conflictsWithArc`.
    #[inline]
    pub(crate) fn conflicts_with_arc(&mut self, from: Point, to: Point, pair: u32) -> bool {
        let candidate = OSeg {
            a: from,
            b: to,
            h: from.y == to.y,
        };
        self.conflicts(&candidate, pair)
    }

    fn conflicts(&mut self, candidate: &OSeg, pair: u32) -> bool {
        let lines = &mut self.lines[if candidate.h { 0 } else { 1 }];
        if lines.lines.is_empty() {
            return false;
        }
        let coordinate = if candidate.h {
            candidate.a.y
        } else {
            candidate.a.x
        };
        if lines.sorted.is_none() {
            let mut sorted: Vec<usize> = (0..lines.lines.len()).collect();
            sorted.sort_by(|&a, &b| ord(lines.lines[a].coordinate - lines.lines[b].coordinate));
            lines.sorted = Some(sorted);
        }
        let sorted = lines.sorted.as_ref().unwrap();
        let threshold = coordinate - EDGE_CLEARANCE_PX;
        let mut low = 0;
        let mut high = sorted.len();
        while low < high {
            let middle = (low + high) >> 1;
            if lines.lines[sorted[middle]].coordinate <= threshold {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let upper = coordinate + EDGE_CLEARANCE_PX;
        for &li in &sorted[low..] {
            let line = &lines.lines[li];
            if line.coordinate >= upper {
                break;
            }
            for (segment, other) in &line.segments {
                if *other != pair && segments_too_close(candidate, segment) {
                    return true;
                }
            }
        }
        false
    }
}
