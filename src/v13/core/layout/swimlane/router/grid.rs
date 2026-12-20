//! `orthogonalRouter/gridSearch.ts` and `orthogonalRouter/routedSegmentIndex.ts`: the A*
//! search's open list, obstacle rows and columns, and routed segments by line.

use std::rc::Rc;

use super::super::{num_key, Pt};
use crate::grid::hash::HashMap;

/// `firstPipeNear`: the first of `sorted` (by coord) within 1 of `at`, or -1.
pub(crate) fn first_pipe_near(sorted: &[f64], at: f64) -> i64 {
    let (mut low, mut high) = (0, sorted.len());
    while low < high {
        let mid = (low + high) >> 1;
        if sorted[mid] - at > -1.0 {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    if low < sorted.len() && (sorted[low] - at).abs() < 1.0 {
        low as i64
    } else {
        -1
    }
}

/// An obstacle: a node's box grown by the router's padding.
#[derive(Clone, Debug)]
pub(crate) struct Obstacle {
    pub node_id: Rc<str>,
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

/// `ObstacleLines`: the boxes each row and column passes through, found once.
pub(crate) struct ObstacleLines {
    rows: HashMap<u64, Vec<usize>>,
    columns: HashMap<u64, Vec<usize>>,
}

impl ObstacleLines {
    pub fn new() -> Self {
        ObstacleLines {
            rows: HashMap::default(),
            columns: HashMap::default(),
        }
    }

    /// `blocksStep`.
    pub fn blocks_step(
        &mut self,
        boxes: &[Obstacle],
        x: f64,
        y: f64,
        span: [f64; 4],
        start: &str,
        end: &str,
    ) -> bool {
        let [min_x, max_x, min_y, max_y] = span;
        if min_x != max_x {
            let row = self.rows.entry(num_key(y)).or_insert_with(|| {
                (0..boxes.len())
                    .filter(|&i| boxes[i].min_y < y && boxes[i].max_y > y)
                    .collect()
            });
            return row.iter().any(|&i| {
                let b = &boxes[i];
                &*b.node_id != start && &*b.node_id != end && b.max_x > min_x && b.min_x < max_x
            });
        }
        let column = self.columns.entry(num_key(x)).or_insert_with(|| {
            (0..boxes.len())
                .filter(|&i| boxes[i].min_x < x && boxes[i].max_x > x)
                .collect()
        });
        column.iter().any(|&i| {
            let b = &boxes[i];
            &*b.node_id != start && &*b.node_id != end && b.max_y > min_y && b.min_y < max_y
        })
    }
}

/// An open-list entry.
#[derive(Clone, Debug)]
pub(crate) struct OpenEntry {
    pub key: Rc<str>,
    pub f: f64,
    pub pt: Pt,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Pushed,
    Sorted,
    Changed,
}

struct Placed {
    entry: OpenEntry,
    placed_f: f64,
    state: State,
    at: usize,
}

/// `OpenList`: the router's open list, kept as a stable sort by `f` before each `shift`
/// would leave it, without sorting it all each time.
pub(crate) struct OpenList {
    all: Vec<Placed>,
    sorted: Vec<usize>,
    pushed: Vec<usize>,
    changed: Vec<usize>,
    by_key: HashMap<Rc<str>, usize>,
    head: usize,
}

impl OpenList {
    pub fn new() -> Self {
        OpenList {
            all: Vec::new(),
            sorted: Vec::new(),
            pushed: Vec::new(),
            changed: Vec::new(),
            by_key: HashMap::default(),
            head: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.sorted.len() - self.head + self.pushed.len()
    }

    pub fn push(&mut self, entry: OpenEntry) {
        let i = self.all.len();
        self.by_key.insert(entry.key.clone(), i);
        self.all.push(Placed {
            placed_f: entry.f,
            entry,
            state: State::Pushed,
            at: usize::MAX,
        });
        self.pushed.push(i);
    }

    pub fn set_f(&mut self, key: &str, f: f64) {
        let Some(&p) = self.by_key.get(key) else {
            return;
        };
        if self.all[p].state == State::Sorted {
            let at = self.index_of(p);
            self.all[p].at = at;
            self.all[p].state = State::Changed;
            self.changed.push(p);
        }
        self.all[p].entry.f = f;
    }

    pub fn shift(&mut self) -> Option<OpenEntry> {
        if !self.changed.is_empty() || !self.pushed.is_empty() {
            self.settle();
        }
        if self.head >= self.sorted.len() {
            return None;
        }
        let first = self.sorted[self.head];
        self.head += 1;
        // Drop the consumed prefix now and then, so positions stay cheap to keep.
        if self.head > 1024 && self.head * 2 > self.sorted.len() {
            self.sorted.drain(..self.head);
            self.head = 0;
        }
        self.by_key.remove(&self.all[first].entry.key);
        Some(self.all[first].entry.clone())
    }

    /// `indexOf`, relative to the live part of `sorted`.
    fn index_of(&self, p: usize) -> usize {
        let pf = self.all[p].placed_f;
        let (mut low, mut high) = (self.head, self.sorted.len());
        while low < high {
            let mid = (low + high) >> 1;
            if self.all[self.sorted[mid]].placed_f - pf < 0.0 {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        while self.sorted[low] != p {
            low += 1;
        }
        low - self.head
    }

    fn settle(&mut self) {
        if self.head > 0 {
            self.sorted.drain(..self.head);
            self.head = 0;
        }
        let mut removed: Vec<usize> = self.changed.iter().map(|&p| self.all[p].at).collect();
        removed.sort_unstable();
        let base = self.sorted.len();
        let mut moving: Vec<(usize, usize)> = self
            .changed
            .iter()
            .map(|&p| (p, self.all[p].at))
            .chain(self.pushed.iter().enumerate().map(|(i, &p)| (p, base + i)))
            .collect();
        let all = &self.all;
        super::super::js_sort(&mut moving, |a, b| {
            let d = all[a.0].entry.f - all[b.0].entry.f;
            if d != 0.0 && !d.is_nan() {
                super::super::ord(d)
            } else {
                a.1.cmp(&b.1)
            }
        });
        for &r in removed.iter().rev() {
            self.sorted.remove(r);
        }
        let standing = |j: usize| {
            let mut skipped = 0;
            for &r in &removed {
                if r > j + skipped {
                    break;
                }
                skipped += 1;
            }
            j + skipped
        };
        let places: Vec<usize> = moving
            .iter()
            .map(|&(p, at)| {
                let f = all[p].entry.f;
                let (mut low, mut high) = (0, self.sorted.len());
                while low < high {
                    let mid = (low + high) >> 1;
                    let order = all[self.sorted[mid]].entry.f - f;
                    if order < 0.0 || (order == 0.0 && standing(mid) < at) {
                        low = mid + 1;
                    } else {
                        high = mid;
                    }
                }
                low
            })
            .collect();
        for i in (0..moving.len()).rev() {
            let p = moving[i].0;
            self.all[p].placed_f = self.all[p].entry.f;
            self.all[p].state = State::Sorted;
            self.sorted.insert(places[i], p);
        }
        self.changed.clear();
        self.pushed.clear();
    }
}

/// A routed segment as `RoutedSegmentIndex` keeps it.
#[derive(Clone, Copy, Debug)]
struct Indexed {
    edge: usize,
    from: f64,
    to: f64,
}

/// `RoutedSegmentIndex`: routed segments by the line they run on.
pub(crate) struct RoutedSegmentIndex {
    coords: [Vec<f64>; 2],
    items: [Vec<Indexed>; 2],
}

fn first_at_least(values: &[f64], limit: f64) -> usize {
    let (mut low, mut high) = (0, values.len());
    while low < high {
        let mid = (low + high) >> 1;
        if values[mid] < limit {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

impl RoutedSegmentIndex {
    pub fn new() -> Self {
        RoutedSegmentIndex {
            coords: [Vec::new(), Vec::new()],
            items: [Vec::new(), Vec::new()],
        }
    }

    /// `add`; `vertical` picks the line list.
    pub fn add(&mut self, vertical: bool, coord: f64, edge: usize, from: f64, to: f64) {
        let k = usize::from(vertical);
        let at = first_at_least(&self.coords[k], coord);
        self.coords[k].insert(at, coord);
        self.items[k].insert(at, Indexed { edge, from, to });
    }

    /// `countAcross`.
    pub fn count_across(
        &self,
        vertical: bool,
        except: usize,
        low: f64,
        high: f64,
        through: f64,
        tolerance: f64,
    ) -> usize {
        let k = usize::from(vertical);
        let (coords, items) = (&self.coords[k], &self.items[k]);
        let mut count = 0;
        let mut i = first_at_least(coords, low);
        while i < items.len() && coords[i] <= high {
            let s = items[i];
            if s.edge != except && s.from - tolerance <= through && s.to + tolerance >= through {
                count += 1;
            }
            i += 1;
        }
        count
    }
}
