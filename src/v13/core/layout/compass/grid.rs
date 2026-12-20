//! Ports `packages/core/src/layout/compass/grid.ts` of Mermaid 13.0.0: grid
//! placement for `compass` (D326, D720). Every node takes a cell, an edge
//! `a:R -- L:b` puts b in the cell to the right of a, and a group is a solid
//! rectangle of cells laid out on its own, innermost first. Integer
//! arithmetic only.
//!
//! TypeScript keeps cells in `Int32Array`s; cell numbers stay far below
//! 2^31 (at most one cell per item a step), so `i64` holds the same values.

use std::collections::HashMap;

/// The grid problem: nodes `0..nodes`, then groups.
pub(crate) struct GridInput<'a> {
    pub nodes: usize,
    /// Each node's group, -1 for none.
    pub node_parent: &'a [i64],
    /// Each group's parent group, -1 for none, always earlier in the list.
    pub group_parent: &'a [i64],
    pub edges: &'a [GridEdge],
    /// Pairs of nodes in order, `row` placing each right of the one before.
    pub hints: &'a [Hint],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GridEdge {
    pub a: usize,
    pub b: usize,
    pub sa: usize,
    pub sb: usize,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Hint {
    pub row: bool,
    pub a: usize,
    pub b: usize,
}

/// Cells of the nodes and cell rectangles of the groups.
#[derive(Clone, Debug, Default)]
pub(crate) struct Grid {
    pub col: Vec<i64>,
    pub row: Vec<i64>,
    pub group_col: Vec<i64>,
    pub group_row: Vec<i64>,
    pub group_cols: Vec<i64>,
    pub group_rows: Vec<i64>,
    pub group_empty: Vec<bool>,
}

pub(crate) const LEFT: usize = 0;
pub(crate) const RIGHT: usize = 1;
pub(crate) const TOP: usize = 2;
pub(crate) const BOTTOM: usize = 3;
pub(crate) const DX: [i64; 4] = [-1, 1, 0, 0];
pub(crate) const DY: [i64; 4] = [0, 0, -1, 1];

const SMALL: i64 = 64;
const OFFSET: i64 = 1 << 25;
const SPAN: i64 = 1 << 26;
const SIZE: i64 = 1 << 24;

fn slide_key(rw: i64, rh: i64, sx: i64, sy: i64) -> i64 {
    ((rw * SIZE + rh) * 3 + sx + 1) * 3 + sy + 1
}

fn cell_key(cx: i64, cy: i64) -> i64 {
    (cx + OFFSET) * SPAN + cy + OFFSET
}

struct Placer {
    n: usize,
    g: usize,
    root: usize,
    parent: Vec<usize>,
    depth: Vec<i64>,
    kids: Vec<Vec<usize>>,
    link_a: Vec<usize>,
    link_b: Vec<usize>,
    side_a: Vec<usize>,
    side_b: Vec<usize>,
    item_a: Vec<usize>,
    item_b: Vec<usize>,
    hint_links: Vec<Vec<usize>>,
    edge_links: Vec<Vec<usize>>,
    x: Vec<i64>,
    y: Vec<i64>,
    w: Vec<i64>,
    h: Vec<i64>,
    placed: Vec<bool>,
    order: Vec<usize>,
    cells: HashMap<i64, usize>,
    large: Vec<usize>,
    reach: HashMap<i64, HashMap<i64, i64>>,
    first: usize,
    hints: usize,
    ax: i64,
    ay: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lists {
    Hint,
    Edge,
}

impl Placer {
    fn new(input: &GridInput) -> Placer {
        let n = input.nodes;
        let g = input.group_parent.len();
        let mut p = Placer {
            n,
            g,
            root: g,
            parent: vec![g; n + g],
            depth: vec![0; g + 1],
            kids: vec![Vec::new(); g + 1],
            link_a: Vec::new(),
            link_b: Vec::new(),
            side_a: Vec::new(),
            side_b: Vec::new(),
            item_a: Vec::new(),
            item_b: Vec::new(),
            hint_links: vec![Vec::new(); n + g],
            edge_links: vec![Vec::new(); n + g],
            x: vec![0; n + g],
            y: vec![0; n + g],
            w: vec![1; n + g],
            h: vec![1; n + g],
            placed: vec![false; n + g],
            order: Vec::new(),
            cells: HashMap::new(),
            large: Vec::new(),
            reach: HashMap::new(),
            first: 0,
            hints: 0,
            ax: 0,
            ay: 0,
        };
        for k in 0..g {
            let q = input.group_parent[k];
            if q >= 0 && q as usize != k {
                p.parent[n + k] = q as usize;
                p.depth[k] = p.depth[q as usize] + 1;
            } else {
                p.depth[k] = 1;
            }
        }
        for i in 0..n {
            let q = input.node_parent[i];
            if q >= 0 {
                p.parent[i] = q as usize;
            }
            let c = p.parent[i];
            p.kids[c].push(i);
        }
        for k in 0..g {
            let c = p.parent[n + k];
            p.kids[c].push(n + k);
        }
        p
    }

    /// The innermost container holding `a` and `b`, and the two of its
    /// children they are in.
    fn meet(&self, a: usize, b: usize) -> (usize, usize, usize) {
        let (mut ia, mut ib) = (a, b);
        let (mut ca, mut cb) = (self.parent[a], self.parent[b]);
        while ca != cb {
            if self.depth[ca] >= self.depth[cb] {
                ia = self.n + ca;
                ca = self.parent[ia];
            } else {
                ib = self.n + cb;
                cb = self.parent[ib];
            }
        }
        (ia, ib, ca)
    }

    fn inside(&self, i: usize, c: usize) -> bool {
        let mut p = self.parent[i];
        while p != c && p != self.root {
            p = self.parent[self.n + p];
        }
        p == c
    }

    fn add_link(&mut self, a: usize, b: usize, sa: usize, sb: usize, lists: Lists) {
        if a == b {
            return;
        }
        let (ia, ib, _) = self.meet(a, b);
        let k = self.link_a.len();
        self.link_a.push(a);
        self.link_b.push(b);
        self.side_a.push(sa);
        self.side_b.push(sb);
        self.item_a.push(ia);
        self.item_b.push(ib);
        let l = match lists {
            Lists::Hint => &mut self.hint_links,
            Lists::Edge => &mut self.edge_links,
        };
        l[ia].push(k);
        l[ib].push(k);
    }

    fn anchor(&mut self, node: usize, item: usize) {
        self.ax = 0;
        self.ay = 0;
        let mut cur = node;
        while cur != item {
            self.ax += self.x[cur];
            self.ay += self.y[cur];
            cur = self.n + self.parent[cur];
        }
    }

    fn put(&mut self, item: usize, px: i64, py: i64) {
        self.x[item] = px;
        self.y[item] = py;
        self.placed[item] = true;
        self.order.push(item);
        if self.w[item] * self.h[item] > SMALL {
            self.large.push(item);
            return;
        }
        for cy in py..py + self.h[item] {
            for cx in px..px + self.w[item] {
                self.cells.insert(cell_key(cx, cy), item);
            }
        }
    }

    fn overlaps(&self, item: usize, rx: i64, ry: i64, rw: i64, rh: i64) -> bool {
        self.x[item] < rx + rw
            && rx < self.x[item] + self.w[item]
            && self.y[item] < ry + rh
            && ry < self.y[item] + self.h[item]
    }

    fn collide(&self, rx: i64, ry: i64, rw: i64, rh: i64) -> Option<usize> {
        if rw * rh > SMALL {
            return self.order[self.first..]
                .iter()
                .copied()
                .find(|&i| self.overlaps(i, rx, ry, rw, rh));
        }
        for cy in ry..ry + rh {
            for cx in rx..rx + rw {
                if let Some(&hit) = self.cells.get(&cell_key(cx, cy)) {
                    return Some(hit);
                }
            }
        }
        self.large
            .iter()
            .copied()
            .find(|&i| self.overlaps(i, rx, ry, rw, rh))
    }

    fn slide(&mut self, rx: i64, ry: i64, rw: i64, rh: i64, sx: i64, sy: i64) -> i64 {
        let corner = cell_key(rx, ry);
        let key = slide_key(rw, rh, sx, sy);
        let mut k = self
            .reach
            .get(&corner)
            .and_then(|m| m.get(&key))
            .copied()
            .unwrap_or(0);
        while let Some(hit) = self.collide(rx + k * sx, ry + k * sy, rw, rh) {
            k = if sx > 0 {
                self.x[hit] + self.w[hit] - rx
            } else if sx < 0 {
                rx + rw - self.x[hit]
            } else if sy > 0 {
                self.y[hit] + self.h[hit] - ry
            } else {
                ry + rh - self.y[hit]
            };
        }
        self.reach.entry(corner).or_default().insert(key, k);
        k
    }

    fn follow(&mut self, from: usize, k: usize) {
        let forward = self.item_a[k] == from;
        let to = if forward {
            self.item_b[k]
        } else {
            self.item_a[k]
        };
        if self.placed[to] {
            return;
        }
        let sp = if forward {
            self.side_a[k]
        } else {
            self.side_b[k]
        };
        let sq = if forward {
            self.side_b[k]
        } else {
            self.side_a[k]
        };
        self.anchor(
            if forward {
                self.link_a[k]
            } else {
                self.link_b[k]
            },
            from,
        );
        let (pax, pay) = (self.ax, self.ay);
        self.anchor(
            if forward {
                self.link_b[k]
            } else {
                self.link_a[k]
            },
            to,
        );
        let mut dx = DX[sp];
        let mut dy = DY[sp];
        let (mut shift_x, mut shift_y) = (0, 0);
        let facing = DX[sp] + DX[sq] == 0 && DY[sp] + DY[sq] == 0;
        if sp == sq {
            dx = if DX[sp] == 0 { 1 } else { 0 };
            dy = 1 - dx;
        } else if !facing {
            shift_x = -DX[sq];
            shift_y = -DY[sq];
        }
        let (mut bx, mut by);
        if dx != 0 {
            bx = if dx > 0 {
                self.x[from] + self.w[from]
            } else {
                self.x[from] - self.w[to]
            };
            by = self.y[from] + pay + shift_y - self.ay;
        } else {
            by = if dy > 0 {
                self.y[from] + self.h[from]
            } else {
                self.y[from] - self.h[to]
            };
            bx = self.x[from] + pax + shift_x - self.ax;
        }
        if facing {
            (bx, by) = self.line_up(to, sp, sq, dx, bx, by);
        } else {
            let far = self.slide(bx, by, self.w[to], self.h[to], dx, dy);
            bx += dx * far;
            by += dy * far;
        }
        let (px, py) = if k < self.hints {
            (bx, by)
        } else {
            self.settle(to, from, k, bx, by)
        };
        self.put(to, px, py);
    }

    fn settle(&mut self, to: usize, from: usize, k: usize, bx: i64, by: i64) -> (i64, i64) {
        let Some((nx, ny)) = self.asked(to, from, k, bx, by) else {
            return (bx, by);
        };
        let sx = if ny == 0 { nx.signum() } else { 0 };
        let sy = ny.signum();
        let far = self.slide(bx + nx, by + ny, self.w[to], self.h[to], sx, sy);
        let cx = bx + nx + sx * far;
        let cy = by + ny + sy * far;
        let links = self.edge_links[to].clone();
        for j in links {
            let skip = if j == k { usize::MAX } else { from };
            if self.need(j, to, cx, cy, skip).is_some() {
                return (bx, by);
            }
        }
        (cx, cy)
    }

    fn asked(&mut self, to: usize, from: usize, k: usize, bx: i64, by: i64) -> Option<(i64, i64)> {
        let (mut nx, mut ny) = (0, 0);
        let links = self.edge_links[to].clone();
        for j in links {
            if j == k {
                continue;
            }
            let Some((mx, my)) = self.need(j, to, bx, by, from) else {
                continue;
            };
            if mx * nx < 0 || my * ny < 0 {
                return None;
            }
            nx = further(mx, nx);
            ny = further(my, ny);
        }
        if nx == 0 && ny == 0 {
            None
        } else {
            Some((nx, ny))
        }
    }

    fn need(&mut self, j: usize, to: usize, px: i64, py: i64, skip: usize) -> Option<(i64, i64)> {
        let to_is_b = self.item_b[j] == to;
        let other = if to_is_b {
            self.item_a[j]
        } else {
            self.item_b[j]
        };
        let so = if to_is_b {
            self.side_a[j]
        } else {
            self.side_b[j]
        };
        let st = if to_is_b {
            self.side_b[j]
        } else {
            self.side_a[j]
        };
        if other == to || other == skip || !self.placed[other] || so == st {
            return None;
        }
        self.anchor(
            if to_is_b {
                self.link_a[j]
            } else {
                self.link_b[j]
            },
            other,
        );
        let o = (self.x[other] + self.ax, self.y[other] + self.ay);
        self.anchor(
            if to_is_b {
                self.link_b[j]
            } else {
                self.link_a[j]
            },
            to,
        );
        shortfall(o, (px + self.ax, py + self.ay), so, st)
    }

    fn line_up(
        &mut self,
        to: usize,
        sp: usize,
        sq: usize,
        dx: i64,
        x0: i64,
        y0: i64,
    ) -> (i64, i64) {
        let (mut bx, mut by) = (x0, y0);
        if self.edge_links[to].len() > 1 {
            let links = self.edge_links[to].clone();
            let mut wanted: Vec<i64> = Vec::new();
            for j in links {
                if let Some(at) = self.wanted_at(j, to, sp, sq, dx) {
                    wanted.push(at);
                }
            }
            if wanted.len() > 1 {
                wanted.sort_unstable();
                let mid = wanted[(wanted.len() - 1) >> 1];
                if dx != 0 {
                    by = mid;
                } else {
                    bx = mid;
                }
            }
        }
        let px = if dx == 0 { 1 } else { 0 };
        let py = 1 - px;
        let (w, h) = (self.w[to], self.h[to]);
        let forth = self.slide(bx, by, w, h, px, py);
        let back = if forth == 0 {
            0
        } else {
            self.slide(bx, by, w, h, -px, -py)
        };
        let near = if forth <= back { forth } else { -back };
        (bx + px * near, by + py * near)
    }

    fn wanted_at(&mut self, j: usize, to: usize, sp: usize, sq: usize, dx: i64) -> Option<i64> {
        let to_is_b = self.item_b[j] == to;
        let other = if to_is_b {
            self.item_a[j]
        } else {
            self.item_b[j]
        };
        if !self.placed[other]
            || (if to_is_b {
                self.side_a[j]
            } else {
                self.side_b[j]
            }) != sp
            || (if to_is_b {
                self.side_b[j]
            } else {
                self.side_a[j]
            }) != sq
        {
            return None;
        }
        self.anchor(
            if to_is_b {
                self.link_a[j]
            } else {
                self.link_b[j]
            },
            other,
        );
        let at = if dx != 0 {
            self.y[other] + self.ay
        } else {
            self.x[other] + self.ax
        };
        self.anchor(
            if to_is_b {
                self.link_b[j]
            } else {
                self.link_a[j]
            },
            to,
        );
        Some(at - if dx != 0 { self.ay } else { self.ax })
    }

    fn grow(&mut self, start: usize) {
        self.cells.clear();
        self.large.clear();
        self.reach.clear();
        self.put(start, 0, 0);
        let mut hint_at = self.first;
        let mut edge_at = self.first;
        let mut link_at = 0;
        loop {
            if hint_at < self.order.len() {
                let from = self.order[hint_at];
                hint_at += 1;
                // `follow` only appends to `order` and never to a link list.
                for i in 0..self.hint_links[from].len() {
                    let k = self.hint_links[from][i];
                    self.follow(from, k);
                }
                continue;
            }
            if edge_at >= self.order.len() {
                break;
            }
            let item = self.order[edge_at];
            if link_at >= self.edge_links[item].len() {
                edge_at += 1;
                link_at = 0;
                continue;
            }
            let k = self.edge_links[item][link_at];
            link_at += 1;
            self.follow(item, k);
        }
    }

    fn layout(&mut self, c: usize) {
        if self.kids[c].is_empty() {
            return;
        }
        self.order.clear();
        let mut starts = Vec::new();
        for i in 0..self.kids[c].len() {
            let start = self.kids[c][i];
            if self.placed[start] {
                continue;
            }
            self.first = self.order.len();
            starts.push(self.first);
            self.grow(start);
        }
        starts.push(self.order.len());
        let (width, height) = self.pack(&starts);
        if c < self.g {
            self.w[self.n + c] = width;
            self.h[self.n + c] = height;
        }
    }

    fn pack(&mut self, starts: &[usize]) -> (i64, i64) {
        let count = starts.len() - 1;
        let mut min_x = vec![0; count];
        let mut min_y = vec![0; count];
        let mut part_w = vec![0; count];
        let mut part_h = vec![0; count];
        let mut area: f64 = 0.0;
        let mut widest = 0;
        for p in 0..count {
            let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
            for &item in &self.order[starts[p]..starts[p + 1]] {
                x0 = x0.min(self.x[item]);
                y0 = y0.min(self.y[item]);
                x1 = x1.max(self.x[item] + self.w[item]);
                y1 = y1.max(self.y[item] + self.h[item]);
            }
            min_x[p] = x0;
            min_y[p] = y0;
            part_w[p] = x1 - x0;
            part_h[p] = y1 - y0;
            area += ((x1 - x0) * (y1 - y0)) as f64;
            widest = widest.max(x1 - x0);
        }
        let limit = (widest as f64).max((area * 2.0).sqrt().ceil());
        let (mut cx, mut cy, mut shelf, mut width) = (0i64, 0i64, 0i64, 0i64);
        for p in 0..count {
            if cx > 0 && (cx + part_w[p]) as f64 > limit {
                cy += shelf;
                cx = 0;
                shelf = 0;
            }
            for i in starts[p]..starts[p + 1] {
                let it = self.order[i];
                self.x[it] = self.x[it] + cx - min_x[p];
                self.y[it] = self.y[it] + cy - min_y[p];
            }
            cx += part_w[p];
            shelf = shelf.max(part_h[p]);
            width = width.max(cx);
        }
        (width, cy + shelf)
    }

    fn result(&self) -> Grid {
        let (n, g, root) = (self.n, self.g, self.root);
        let mut group_col = vec![0; g];
        let mut group_row = vec![0; g];
        let mut group_empty = vec![false; g];
        for k in 0..g {
            let p = self.parent[n + k];
            group_col[k] = self.x[n + k] + if p == root { 0 } else { group_col[p] };
            group_row[k] = self.y[n + k] + if p == root { 0 } else { group_row[p] };
            group_empty[k] = self.kids[k].is_empty();
        }
        let mut col = vec![0; n];
        let mut row = vec![0; n];
        for i in 0..n {
            let p = self.parent[i];
            col[i] = self.x[i] + if p == root { 0 } else { group_col[p] };
            row[i] = self.y[i] + if p == root { 0 } else { group_row[p] };
        }
        Grid {
            col,
            row,
            group_col,
            group_row,
            group_cols: self.w[n..].to_vec(),
            group_rows: self.h[n..].to_vec(),
            group_empty,
        }
    }
}

fn offset(sp: usize, sq: usize) -> Option<(i64, i64)> {
    if sp == sq {
        return None;
    }
    if DX[sp] + DX[sq] == 0 && DY[sp] + DY[sq] == 0 {
        return Some((DX[sp], DY[sp]));
    }
    Some((DX[sp] - DX[sq], DY[sp] - DY[sq]))
}

fn further(a: i64, b: i64) -> i64 {
    if a.abs() > b.abs() {
        a
    } else {
        b
    }
}

fn shortfall(o: (i64, i64), t: (i64, i64), so: usize, st: usize) -> Option<(i64, i64)> {
    let (ox, oy) = o;
    let (tx, ty) = t;
    let (mut mx, mut my) = (0, 0);
    for (ux, uy) in [(DX[so], DY[so]), (-DX[st], -DY[st])] {
        if ux != 0 && (tx - ox) * ux < 1 {
            mx = ox + ux - tx;
        }
        if uy != 0 && (ty - oy) * uy < 1 {
            my = oy + uy - ty;
        }
    }
    if mx == 0 && my == 0 {
        None
    } else {
        Some((mx, my))
    }
}

fn step_sides(dx: i64, dy: i64) -> (usize, usize) {
    let sa = if dx != 0 {
        [LEFT, RIGHT][((dx + 1) >> 1) as usize]
    } else {
        [TOP, BOTTOM][((dy + 1) >> 1) as usize]
    };
    let sb = if dy != 0 {
        [BOTTOM, TOP][((dy + 1) >> 1) as usize]
    } else {
        [RIGHT, LEFT][((dx + 1) >> 1) as usize]
    };
    (sa, sb)
}

fn add_twins(placer: &mut Placer, edges: &[GridEdge]) {
    let mut last: HashMap<usize, (usize, i64, i64)> = HashMap::new();
    for e in edges {
        add_twin(placer, &mut last, e.a, e.sa, e.b, e.sb);
        add_twin(placer, &mut last, e.b, e.sb, e.a, e.sa);
    }
}

fn add_twin(
    placer: &mut Placer,
    last: &mut HashMap<usize, (usize, i64, i64)>,
    o: usize,
    so: usize,
    end: usize,
    se: usize,
) {
    let Some(off) = offset(so, se) else {
        return;
    };
    let prev = last.insert(o, (end, off.0, off.1));
    let Some(prev) = prev else { return };
    if prev.0 == end || placer.inside(o, placer.meet(prev.0, end).2) {
        return;
    }
    let dx = (off.0 - prev.1).signum();
    let dy = (off.1 - prev.2).signum();
    if dx == 0 && dy == 0 {
        return;
    }
    let (sa, sb) = step_sides(dx, dy);
    placer.add_link(prev.0, end, sa, sb, Lists::Edge);
}

/// Grid placement from edge sides (`placeOnGrid`).
pub(crate) fn place_on_grid(input: &GridInput) -> Grid {
    let mut placer = Placer::new(input);
    for hint in input.hints {
        let (sa, sb) = if hint.row {
            (RIGHT, LEFT)
        } else {
            (BOTTOM, TOP)
        };
        placer.add_link(hint.a, hint.b, sa, sb, Lists::Hint);
    }
    placer.hints = placer.link_a.len();
    for like_sides in [false, true] {
        for e in input.edges {
            if (e.sa == e.sb) != like_sides {
                continue;
            }
            placer.add_link(e.a, e.b, e.sa, e.sb, Lists::Edge);
        }
    }
    add_twins(&mut placer, input.edges);
    for c in (0..placer.g).rev() {
        placer.layout(c);
    }
    placer.layout(placer.root);
    placer.result()
}
