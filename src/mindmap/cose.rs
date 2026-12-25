//! The CoSE-Bilkent force-directed layout (`cytoscape-cose-bilkent` 4.1.0 on
//! `cose-base` 1.0.3 and `layout-base` 1.0.2), as Mermaid 12.3 runs it for
//! mindmaps: `quality: 'proof'`, `randomize: true`, no animation.
//!
//! Mindmaps are flat trees, so only that path is ported: the tree is first
//! placed radially (no random numbers are drawn), then the spring embedder
//! runs with the FR-grid repulsion. The arithmetic follows the JavaScript
//! operation by operation, so the positions match to the last bit.

const EDGE_LENGTH: f64 = 50.0;
const SPRING: f64 = 0.45;
const REPULSION: f64 = 4500.0;
const MIN_REPULSION_DIST: f64 = EDGE_LENGTH / 10.0;
const MARGIN: f64 = 15.0;
const MAX_ITERATIONS: usize = 2500;
const CONVERGENCE_CHECK_PERIOD: usize = 100;
const GRID_CALCULATION_CHECK_PERIOD: usize = 10;
const COMPONENT_SEPARATION: f64 = 60.0;
const WORLD_CENTER_X: f64 = 1200.0;
const WORLD_CENTER_Y: f64 = 900.0;
const WORLD_BOUNDARY: f64 = 1_000_000.0;
const MAX_NODE_DISPLACEMENT: f64 = 300.0;

#[derive(Clone, Copy, Default)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn right(&self) -> f64 {
        self.x + self.w
    }
    fn bottom(&self) -> f64 {
        self.y + self.h
    }
    fn cx(&self) -> f64 {
        self.x + self.w / 2.0
    }
    fn cy(&self) -> f64 {
        self.y + self.h / 2.0
    }
    fn intersects(&self, a: &Rect) -> bool {
        !(self.right() < a.x || self.bottom() < a.y || a.right() < self.x || a.bottom() < self.y)
    }
}

#[derive(Default)]
struct Node {
    rect: Rect,
    edges: Vec<usize>,
    spring: (f64, f64),
    repulsion: (f64, f64),
    grid: (usize, usize, usize, usize),
    surrounding: Vec<usize>,
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `IGeometry.getIntersection2`: the clipping points of the line between
/// the centers with each rectangle; `true` when the rectangles overlap.
fn intersection(a: &Rect, b: &Rect, r: &mut [f64; 4]) -> bool {
    let (p1x, p1y, p2x, p2y) = (a.cx(), a.cy(), b.cx(), b.cy());
    if a.intersects(b) {
        *r = [p1x, p1y, p2x, p2y];
        return true;
    }
    let (tlax, tlay, trax, blax, blay, brax) = (a.x, a.y, a.right(), a.x, a.bottom(), a.right());
    let (hwa, hha) = (a.w / 2.0, a.h / 2.0);
    let (tlbx, tlby, trbx, blbx, blby, brbx) = (b.x, b.y, b.right(), b.x, b.bottom(), b.right());
    let (hwb, hhb) = (b.w / 2.0, b.h / 2.0);
    let (mut a_found, mut b_found) = (false, false);
    if p1x == p2x {
        if p1y > p2y {
            *r = [p1x, tlay, p2x, blby];
        } else if p1y < p2y {
            *r = [p1x, blay, p2x, tlby];
        }
        return false;
    }
    if p1y == p2y {
        if p1x > p2x {
            *r = [tlax, p1y, trbx, p2y];
        } else {
            *r = [trax, p1y, tlbx, p2y];
        }
        return false;
    }
    let slope_a = a.h / a.w;
    let slope_b = b.h / b.w;
    let sp = (p2y - p1y) / (p2x - p1x);
    if -slope_a == sp {
        if p1x > p2x {
            r[0] = blax;
            r[1] = blay;
        } else {
            r[0] = trax;
            r[1] = tlay;
        }
        a_found = true;
    } else if slope_a == sp {
        if p1x > p2x {
            r[0] = tlax;
            r[1] = tlay;
        } else {
            r[0] = brax;
            r[1] = blay;
        }
        a_found = true;
    }
    if -slope_b == sp {
        if p2x > p1x {
            r[2] = blbx;
            r[3] = blby;
        } else {
            r[2] = trbx;
            r[3] = tlby;
        }
        b_found = true;
    } else if slope_b == sp {
        if p2x > p1x {
            r[2] = tlbx;
            r[3] = tlby;
        } else {
            r[2] = brbx;
            r[3] = blby;
        }
        b_found = true;
    }
    if a_found && b_found {
        return false;
    }
    let card = |slope: f64, line: u8| if slope > sp { line } else { 1 + line % 4 };
    let (ca, cb) = if p1x > p2x {
        if p1y > p2y {
            (card(slope_a, 4), card(slope_b, 2))
        } else {
            (card(-slope_a, 3), card(-slope_b, 1))
        }
    } else if p1y > p2y {
        (card(-slope_a, 1), card(-slope_b, 3))
    } else {
        (card(slope_a, 2), card(slope_b, 4))
    };
    if !a_found {
        match ca {
            1 => {
                r[0] = p1x + (-hha) / sp;
                r[1] = tlay;
            }
            2 => {
                r[0] = brax;
                r[1] = p1y + hwa * sp;
            }
            3 => {
                r[0] = p1x + hha / sp;
                r[1] = blay;
            }
            _ => {
                r[0] = blax;
                r[1] = p1y + (-hwa) * sp;
            }
        }
    }
    if !b_found {
        match cb {
            1 => {
                r[2] = p2x + (-hhb) / sp;
                r[3] = tlby;
            }
            2 => {
                r[2] = brbx;
                r[3] = p2y + hwb * sp;
            }
            3 => {
                r[2] = p2x + hhb / sp;
                r[3] = blby;
            }
            _ => {
                r[2] = blbx;
                r[3] = p2y + (-hwb) * sp;
            }
        }
    }
    false
}

/// `IGeometry.calcSeparationAmount`.
fn separation(a: &Rect, b: &Rect, buffer: f64) -> [f64; 2] {
    let dir_x = if a.cx() < b.cx() { -1.0 } else { 1.0 };
    let dir_y = if a.cy() < b.cy() { -1.0 } else { 1.0 };
    let mut o = [
        a.right().min(b.right()) - a.x.max(b.x),
        a.bottom().min(b.bottom()) - a.y.max(b.y),
    ];
    if a.x <= b.x && a.right() >= b.right() {
        o[0] += (b.x - a.x).min(a.right() - b.right());
    } else if b.x <= a.x && b.right() >= a.right() {
        o[0] += (a.x - b.x).min(b.right() - a.right());
    }
    if a.y <= b.y && a.bottom() >= b.bottom() {
        o[1] += (b.y - a.y).min(a.bottom() - b.bottom());
    } else if b.y <= a.y && b.bottom() >= a.bottom() {
        o[1] += (a.y - b.y).min(b.bottom() - a.bottom());
    }
    let mut slope = ((b.cy() - a.cy()) / (b.cx() - a.cx())).abs();
    if b.cy() == a.cy() && b.cx() == a.cx() {
        slope = 1.0;
    }
    let mut move_y = slope * o[0];
    let mut move_x = o[1] / slope;
    if o[0] < move_x {
        move_x = o[0];
    } else {
        move_y = o[1];
    }
    [
        -dir_x * ((move_x / 2.0) + buffer),
        -dir_y * ((move_y / 2.0) + buffer),
    ]
}

struct Layout {
    nodes: Vec<Node>,
    edges: Vec<(usize, usize)>,
    bounds: (f64, f64, f64, f64),
    grid: Vec<Vec<Vec<usize>>>,
    total_iterations: usize,
    cooling_factor: f64,
    total_displacement: f64,
    old_total_displacement: f64,
    max_iterations: usize,
    threshold: f64,
}

impl Layout {
    fn other(&self, e: usize, n: usize) -> usize {
        let (s, t) = self.edges[e];
        if s == n {
            t
        } else {
            s
        }
    }

    fn neighbors(&self, n: usize) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for &e in &self.nodes[n].edges {
            let o = self.other(e, n);
            if !out.contains(&o) {
                out.push(o);
            }
        }
        out
    }

    /// `LGraph.updateBounds` of the root graph.
    fn update_bounds(&mut self) {
        let (mut l, mut r, mut t, mut b) = (
            f64::from(i32::MAX),
            -f64::from(i32::MAX),
            f64::from(i32::MAX),
            -f64::from(i32::MAX),
        );
        for n in &self.nodes {
            l = if l > n.rect.x { n.rect.x } else { l };
            r = if r < n.rect.right() {
                n.rect.right()
            } else {
                r
            };
            t = if t > n.rect.y { n.rect.y } else { t };
            b = if b < n.rect.bottom() {
                n.rect.bottom()
            } else {
                b
            };
        }
        let (w, h) = (r - l, b - t);
        self.bounds = (l - MARGIN, l + w + MARGIN, t - MARGIN, t + h + MARGIN);
    }

    /// `Layout.transform`: moves the drawing so that its top left corner
    /// (margin included) lands on `(x, y)`.
    fn transform(&mut self, x: f64, y: f64) {
        let (mut top, mut left) = (f64::from(i32::MAX), f64::from(i32::MAX));
        for n in &self.nodes {
            if top > n.rect.y {
                top = n.rect.y;
            }
            if left > n.rect.x {
                left = n.rect.x;
            }
        }
        let (dx, dy) = (left - MARGIN, top - MARGIN);
        for n in &mut self.nodes {
            let (l, t) = (clamp(n.rect.x), clamp(n.rect.y));
            n.rect.x = x + (l - dx);
            n.rect.y = y + (t - dy);
        }
    }

    /// `Layout.getFlatForest`: the components in BFS order.
    fn flat_forest(&self) -> Vec<Vec<usize>> {
        let mut forest = Vec::new();
        let mut unprocessed: Vec<usize> = (0..self.nodes.len()).collect();
        while let Some(&first) = unprocessed.first() {
            let mut visited: Vec<usize> = Vec::new();
            let mut parents: Vec<Option<usize>> = vec![None; self.nodes.len()];
            let mut queue = std::collections::VecDeque::from([first]);
            while let Some(cur) = queue.pop_front() {
                if !visited.contains(&cur) {
                    visited.push(cur);
                }
                for &e in &self.nodes[cur].edges {
                    let nb = self.other(e, cur);
                    if parents[cur] != Some(nb) {
                        if visited.contains(&nb) {
                            return Vec::new();
                        }
                        queue.push_back(nb);
                        parents[nb] = Some(cur);
                    }
                }
            }
            unprocessed.retain(|n| !visited.contains(n));
            forest.push(visited);
        }
        forest
    }

    /// `Layout.findCenterOfTree`, including its habit of skipping every other
    /// node while it removes them from the list it walks.
    fn center_of_tree(&self, nodes: &[usize]) -> usize {
        let mut list = nodes.to_vec();
        if list.len() == 1 || list.len() == 2 {
            return list[0];
        }
        let mut removed: Vec<usize> = Vec::new();
        let mut degrees = vec![0usize; self.nodes.len()];
        for &n in &list {
            let d = self.neighbors(n).len();
            degrees[n] = d;
            if d == 1 {
                removed.push(n);
            }
        }
        let mut temp: Vec<usize>;
        loop {
            temp = Vec::new();
            let mut i = 0;
            while i < list.len() {
                let node = list[i];
                list.remove(i);
                for nb in self.neighbors(node) {
                    if !removed.contains(&nb) {
                        let d = degrees[nb] - 1;
                        if d == 1 {
                            temp.push(nb);
                        }
                        degrees[nb] = d;
                    }
                }
                i += 1;
            }
            removed.extend_from_slice(&temp);
            if list.len() == 1 || list.len() == 2 {
                return list[0];
            }
            if list.is_empty() {
                // JavaScript would loop forever; never reached by trees.
                return nodes[0];
            }
        }
    }

    fn set_center(&mut self, n: usize, cx: f64, cy: f64) {
        let r = &mut self.nodes[n].rect;
        r.x = cx - r.w / 2.0;
        r.y = cy - r.h / 2.0;
    }

    /// `CoSELayout.branchRadialLayout`.
    fn branch_radial(
        &mut self,
        node: usize,
        parent: Option<usize>,
        start: f64,
        end: f64,
        distance: f64,
        sep: f64,
    ) {
        let mut half = ((end - start) + 1.0) / 2.0;
        if half < 0.0 {
            half += 180.0;
        }
        let angle = (half + start) % 360.0;
        let teta = (angle * (2.0 * std::f64::consts::PI)) / 360.0;
        let x = distance * cos(teta);
        let y = distance * sin(teta);
        self.set_center(node, x, y);
        let neighbor_edges = self.nodes[node].edges.clone();
        let mut child_count = neighbor_edges.len() as f64;
        if parent.is_some() {
            child_count -= 1.0;
        }
        let inc = neighbor_edges.len();
        let start_index = match parent {
            Some(p) => {
                let e = neighbor_edges
                    .iter()
                    .position(|&e| self.other(e, node) == p)
                    .unwrap_or(0);
                (e + 1) % inc
            }
            None => 0,
        };
        let step = (end - start).abs() / child_count;
        let mut branch = 0.0;
        let mut i = start_index;
        while branch != child_count {
            let nb = self.other(neighbor_edges[i], node);
            i = (i + 1) % inc;
            if Some(nb) == parent {
                continue;
            }
            let cs = (start + branch * step) % 360.0;
            let ce = (cs + step) % 360.0;
            self.branch_radial(nb, Some(node), cs, ce, distance + sep, sep);
            branch += 1.0;
        }
    }

    /// `CoSELayout.radialLayout`: returns the bottom right corner.
    fn radial(&mut self, tree: &[usize], center: usize, sx: f64, sy: f64) -> (f64, f64) {
        let mut max_diag = f64::from(i32::MIN);
        for &n in tree {
            let r = self.nodes[n].rect;
            let d = (r.w * r.w + r.h * r.h).sqrt();
            if d > max_diag {
                max_diag = d;
            }
        }
        let sep = max_diag.max(EDGE_LENGTH);
        self.branch_radial(center, None, 0.0, 359.0, 0.0, sep);
        let (mut l, mut r, mut t, mut b) = (
            f64::from(i32::MAX),
            -f64::from(i32::MAX),
            f64::from(i32::MAX),
            -f64::from(i32::MAX),
        );
        for &n in tree {
            let rc = self.nodes[n].rect;
            l = if l > rc.x { rc.x } else { l };
            r = if r < rc.right() { rc.right() } else { r };
            t = if t > rc.y { rc.y } else { t };
            b = if b < rc.bottom() { rc.bottom() } else { b };
        }
        let (bw, bh) = (r - l, b - t);
        for &n in tree {
            let rc = &mut self.nodes[n].rect;
            let (x, y) = (clamp(rc.x), clamp(rc.y));
            rc.x = sx + (x - l);
            rc.y = sy + (y - t);
        }
        (sx + ((l + bw) - l), sy + ((t + bh) - t))
    }

    /// `CoSELayout.positionNodesRadially`.
    fn position_radially(&mut self, forest: &[Vec<usize>]) {
        let columns = (forest.len() as f64).sqrt().ceil() as usize;
        let (mut height, mut cur_y, mut cur_x) = (0.0, 0.0, 0.0);
        let mut point = (0.0, 0.0);
        for (i, tree) in forest.iter().enumerate() {
            if i % columns == 0 {
                cur_x = 0.0;
                cur_y = height;
                if i != 0 {
                    cur_y += COMPONENT_SEPARATION;
                }
                height = 0.0;
            }
            let center = self.center_of_tree(tree);
            point = self.radial(tree, center, cur_x, cur_y);
            if point.1 > height {
                height = point.1.floor();
            }
            cur_x = (point.0 + COMPONENT_SEPARATION).floor();
        }
        self.transform(
            WORLD_CENTER_X - point.0 / 2.0,
            WORLD_CENTER_Y - point.1 / 2.0,
        );
    }

    fn update_grid(&mut self, range: f64) {
        let (l, r, t, b) = self.bounds;
        let sx = ((r - l) / range).ceil() as usize;
        let sy = ((b - t) / range).ceil() as usize;
        self.grid = vec![vec![Vec::new(); sy]; sx];
        for n in 0..self.nodes.len() {
            let rc = self.nodes[n].rect;
            let x0 = ((rc.x - l) / range).floor() as usize;
            let x1 = ((rc.w + rc.x - l) / range).floor() as usize;
            let y0 = ((rc.y - t) / range).floor() as usize;
            let y1 = ((rc.h + rc.y - t) / range).floor() as usize;
            for i in x0..=x1 {
                for j in y0..=y1 {
                    if let Some(cell) = self.grid.get_mut(i).and_then(|c| c.get_mut(j)) {
                        cell.push(n);
                    }
                }
            }
            self.nodes[n].grid = (x0, x1, y0, y1);
        }
    }

    fn spring_forces(&mut self) {
        for e in 0..self.edges.len() {
            let (s, t) = self.edges[e];
            let mut c = [0.0; 4];
            if intersection(&self.nodes[t].rect, &self.nodes[s].rect, &mut c) {
                continue;
            }
            let mut lx = c[0] - c[2];
            let mut ly = c[1] - c[3];
            if lx.abs() < 1.0 {
                lx = sign(lx);
            }
            if ly.abs() < 1.0 {
                ly = sign(ly);
            }
            let length = (lx * lx + ly * ly).sqrt();
            if length == 0.0 {
                continue;
            }
            let force = SPRING * (length - EDGE_LENGTH);
            let fx = force * (lx / length);
            let fy = force * (ly / length);
            self.nodes[s].spring.0 += fx;
            self.nodes[s].spring.1 += fy;
            self.nodes[t].spring.0 -= fx;
            self.nodes[t].spring.1 -= fy;
        }
    }

    fn repulsion_force(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.nodes[a].rect, self.nodes[b].rect);
        let (fx, fy);
        if ra.intersects(&rb) {
            let o = separation(&ra, &rb, EDGE_LENGTH / 2.0);
            let k = 1.0 * 1.0 / (1.0 + 1.0);
            let (rx, ry) = (2.0 * o[0], 2.0 * o[1]);
            fx = k * rx;
            fy = k * ry;
        } else {
            let mut c = [0.0; 4];
            intersection(&ra, &rb, &mut c);
            let mut dx = c[2] - c[0];
            let mut dy = c[3] - c[1];
            if dx.abs() < MIN_REPULSION_DIST {
                dx = sign(dx) * MIN_REPULSION_DIST;
            }
            if dy.abs() < MIN_REPULSION_DIST {
                dy = sign(dy) * MIN_REPULSION_DIST;
            }
            let sq = dx * dx + dy * dy;
            let d = sq.sqrt();
            let force = REPULSION * 1.0 * 1.0 / sq;
            fx = force * dx / d;
            fy = force * dy / d;
        }
        self.nodes[a].repulsion.0 -= fx;
        self.nodes[a].repulsion.1 -= fy;
        self.nodes[b].repulsion.0 += fx;
        self.nodes[b].repulsion.1 += fy;
    }

    fn repulsion_forces(&mut self, range: f64) {
        let refresh = self.total_iterations % GRID_CALCULATION_CHECK_PERIOD == 1;
        if refresh {
            self.update_grid(range);
        }
        let mut processed = vec![false; self.nodes.len()];
        // The last node whose surroundings each node was added to.
        let mut added_to = vec![usize::MAX; self.nodes.len()];
        for a in 0..self.nodes.len() {
            if refresh {
                let mut surrounding: Vec<usize> = Vec::new();
                let (x0, x1, y0, y1) = self.nodes[a].grid;
                let ra = self.nodes[a].rect;
                for i in x0 as isize - 1..x1 as isize + 2 {
                    for j in y0 as isize - 1..y1 as isize + 2 {
                        if i < 0 || j < 0 || i as usize >= self.grid.len() {
                            continue;
                        }
                        let col = &self.grid[i as usize];
                        if self.grid[0].len() <= j as usize {
                            continue;
                        }
                        for &b in &col[j as usize] {
                            if b == a || processed[b] || added_to[b] == a {
                                continue;
                            }
                            let rb = self.nodes[b].rect;
                            let dx = (ra.cx() - rb.cx()).abs() - ((ra.w / 2.0) + (rb.w / 2.0));
                            let dy = (ra.cy() - rb.cy()).abs() - ((ra.h / 2.0) + (rb.h / 2.0));
                            if dx <= range && dy <= range {
                                surrounding.push(b);
                                added_to[b] = a;
                            }
                        }
                    }
                }
                self.nodes[a].surrounding = surrounding;
            }
            for k in 0..self.nodes[a].surrounding.len() {
                let b = self.nodes[a].surrounding[k];
                self.repulsion_force(a, b);
            }
            processed[a] = true;
        }
    }

    fn move_nodes(&mut self) {
        let cf = self.cooling_factor;
        let limit = cf * MAX_NODE_DISPLACEMENT;
        for n in &mut self.nodes {
            let mut dx = cf * (n.spring.0 + n.repulsion.0 + 0.0) / 1.0;
            let mut dy = cf * (n.spring.1 + n.repulsion.1 + 0.0) / 1.0;
            if dx.abs() > limit {
                dx = limit * sign(dx);
            }
            if dy.abs() > limit {
                dy = limit * sign(dy);
            }
            n.rect.x += dx;
            n.rect.y += dy;
            self.total_displacement += dx.abs() + dy.abs();
            n.spring = (0.0, 0.0);
            n.repulsion = (0.0, 0.0);
        }
    }

    fn converged(&mut self) -> bool {
        let oscillating = self.total_iterations as f64 > self.max_iterations as f64 / 3.0
            && (self.total_displacement - self.old_total_displacement).abs() < 2.0;
        let converged = self.total_displacement < self.threshold;
        self.old_total_displacement = self.total_displacement;
        converged || oscillating
    }

    /// One `CoSELayout.tick`; `true` when the layout is done.
    fn tick(&mut self, cooling_cycle: &mut f64) -> bool {
        self.total_iterations += 1;
        if self.total_iterations == self.max_iterations {
            return true;
        }
        if self.total_iterations % CONVERGENCE_CHECK_PERIOD == 0 {
            if self.converged() {
                return true;
            }
            *cooling_cycle += 1.0;
            // `max(1 - pow(cycle, ln(96) / ln(25)) / 100, 0.04)`, as Chromium
            // computes it; tabulated so no platform `pow` or `ln` is needed.
            let cycle = (*cooling_cycle as usize).clamp(1, COOLING.len());
            self.cooling_factor = COOLING[cycle - 1];
        }
        self.total_displacement = 0.0;
        self.update_bounds();
        self.spring_forces();
        self.repulsion_forces(2.0 * (0.0 + 1.0) * EDGE_LENGTH);
        self.move_nodes();
        false
    }
}

/// The cooling factor after each of the 25 convergence checks.
const COOLING: [f64; 25] = [
    0.99,
    0.9732786204428374,
    0.9525151236535068,
    0.9285967874562051,
    0.9020204102886729,
    0.8731138595920421,
    0.8421137294634122,
    0.8092007656016499,
    0.774518651835825,
    0.738185019446856,
    0.7002983789437909,
    0.6609427281615525,
    0.6201907491560341,
    0.5781061038126976,
    0.5347451298077495,
    0.4901581238425645,
    0.4443903325565851,
    0.39748273126443445,
    0.34947264538900424,
    0.3003942530888285,
    0.2502789966761161,
    0.19915592298601115,
    0.14705196767651163,
    0.09399219475887743,
    0.04,
];

// Chromium's `Math.sin` and `Math.cos` (glibc's, as V8 ships them) round
// correctly where the system libm may be off by one unit in the last place,
// so they are computed here in double-double precision and rounded once.

/// `a + b` as an unevaluated sum.
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bb = s - a;
    (s, (a - (s - bb)) + (b - bb))
}

fn dd_add(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (s, e) = two_sum(a.0, b.0);
    let e = e + a.1 + b.1;
    two_sum(s, e)
}

fn dd_mul(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let p = a.0 * b.0;
    let e = a.0.mul_add(b.0, -p) + (a.0 * b.1 + a.1 * b.0);
    two_sum(p, e)
}

/// `sin` (`cosine = false`) or `cos` of `x`, correctly rounded for the
/// angles a layout produces (|x| below a few thousand).
fn sin_cos(x: f64, cosine: bool) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    // pi/2 as a sum of three doubles.
    const PIO2: [f64; 3] = [
        std::f64::consts::FRAC_PI_2,
        6.123_233_995_736_766e-17,
        -1.497_384_904_859_169_8e-33,
    ];
    let k = (x / PIO2[0]).round();
    let mut r = (x, 0.0);
    for p in PIO2 {
        let q = k * p;
        let e = k.mul_add(p, -q);
        r = dd_add(r, (-q, -e));
    }
    let r2 = dd_mul(r, r);
    // Taylor series of sin(r) and cos(r), |r| <= pi/4.
    let mut s_term = r;
    let mut s_sum = r;
    let mut c_term = (1.0, 0.0);
    let mut c_sum = (1.0, 0.0);
    for n in 1..=16 {
        let n = n as f64;
        let (ms, mc) = ((2.0 * n) * (2.0 * n + 1.0), (2.0 * n - 1.0) * (2.0 * n));
        let (ds, dc) = (1.0 / ms, 1.0 / mc);
        let ds = (ds, (-ds).mul_add(ms, 1.0) / ms);
        let dc = (dc, (-dc).mul_add(mc, 1.0) / mc);
        s_term = dd_mul(dd_mul(s_term, r2), ds);
        s_term = (-s_term.0, -s_term.1);
        c_term = dd_mul(dd_mul(c_term, r2), dc);
        c_term = (-c_term.0, -c_term.1);
        s_sum = dd_add(s_sum, s_term);
        c_sum = dd_add(c_sum, c_term);
    }
    let quadrant = (k as i64).rem_euclid(4) + i64::from(cosine);
    let v = match quadrant % 4 {
        0 => s_sum,
        1 => c_sum,
        2 => (-s_sum.0, -s_sum.1),
        _ => (-c_sum.0, -c_sum.1),
    };
    v.0 + v.1
}

fn sin(x: f64) -> f64 {
    sin_cos(x, false)
}

fn cos(x: f64) -> f64 {
    sin_cos(x, true)
}

fn clamp(v: f64) -> f64 {
    v.clamp(-WORLD_BOUNDARY, WORLD_BOUNDARY)
}

/// Lays out `sizes` (width, height) linked by `edges` (source, target), in
/// that order, and returns the node centers.
pub(super) fn layout(sizes: &[(f64, f64)], edges: &[(usize, usize)]) -> Vec<(f64, f64)> {
    if sizes.is_empty() {
        return Vec::new();
    }
    let mut l = Layout {
        nodes: sizes
            .iter()
            .map(|&(w, h)| Node {
                rect: Rect {
                    x: 0.0 - w / 2.0,
                    y: 0.0 - h / 2.0,
                    w,
                    h,
                },
                ..Node::default()
            })
            .collect(),
        edges: Vec::new(),
        bounds: (0.0, 0.0, 0.0, 0.0),
        grid: Vec::new(),
        total_iterations: 0,
        cooling_factor: 1.0,
        total_displacement: 0.0,
        old_total_displacement: 0.0,
        max_iterations: (sizes.len() * 5).max(MAX_ITERATIONS),
        threshold: (3.0 * EDGE_LENGTH) / 100.0 * sizes.len() as f64,
    };
    for &(s, t) in edges {
        if s == t || l.nodes[s].edges.iter().any(|&e| l.other(e, s) == t) {
            continue;
        }
        let e = l.edges.len();
        l.edges.push((s, t));
        l.nodes[s].edges.push(e);
        l.nodes[t].edges.push(e);
    }
    let forest = l.flat_forest();
    if forest.is_empty() {
        // Not a forest: Mermaid would scatter the nodes with its seeded
        // generator; mindmaps are always trees.
        return l.nodes.iter().map(|n| (n.rect.cx(), n.rect.cy())).collect();
    }
    l.position_radially(&forest);
    let mut cycle = 0.0;
    while !l.tick(&mut cycle) {}
    l.update_bounds();
    l.transform(0.0, 0.0);
    l.nodes.iter().map(|n| (n.rect.cx(), n.rect.cy())).collect()
}
