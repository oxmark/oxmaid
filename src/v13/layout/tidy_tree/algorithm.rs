//! Ports `packages/layout-tidy-tree/src/algorithm.ts` (Mermaid 13.0.0): van der Ploeg's (2014)
//! linear-time non-layered tidy tree ("Drawing Non-layered Tidy Trees in Linear Time"), with
//! iterative traversals. The nodes of one tree live in an arena ([`Tidy`]); a node's children,
//! threads and extremes are indexes into it.

/// `VIRTUAL_LABEL_INDEX`: the index of an edge-label spacer, which is no graph node.
pub(crate) const VIRTUAL_LABEL_INDEX: isize = -2;

/// `TidyNode`.
#[derive(Clone, Debug)]
pub(crate) struct TidyNode {
    /// Index in `graph.nodes`, or [`VIRTUAL_LABEL_INDEX`].
    pub index: isize,
    /// Padded breadth (node breadth + sibling gap).
    pub width: f64,
    /// Padded depth (node depth + rank gap).
    pub height: f64,
    /// Depth of the node's leading edge from the root.
    pub y: f64,
    pub children: Vec<usize>,
    /// Final breadth of the leading edge.
    pub x: f64,
    preliminary: f64,
    modifier: f64,
    shift: f64,
    change: f64,
    left_thread: Option<usize>,
    right_thread: Option<usize>,
    extreme_left: usize,
    extreme_right: usize,
    mod_sum_left: f64,
    mod_sum_right: f64,
}

/// The arena of one layout run.
#[derive(Default)]
pub(crate) struct Tidy {
    pub nodes: Vec<TidyNode>,
}

/// `ContourBound`: the deepest bottom of the preceding left siblings (van der Ploeg's IYL).
struct Bound {
    low_y: f64,
    index: usize,
    next: Option<usize>,
}

impl Tidy {
    /// `createTidyNode`.
    pub(crate) fn add(
        &mut self,
        index: isize,
        width: f64,
        height: f64,
        y: f64,
        children: Vec<usize>,
    ) -> usize {
        let at = self.nodes.len();
        self.nodes.push(TidyNode {
            index,
            width,
            height,
            y,
            children,
            x: 0.0,
            preliminary: 0.0,
            modifier: 0.0,
            shift: 0.0,
            change: 0.0,
            left_thread: None,
            right_thread: None,
            extreme_left: at,
            extreme_right: at,
            mod_sum_left: 0.0,
            mod_sum_right: 0.0,
        });
        at
    }

    fn bottom(&self, n: usize) -> f64 {
        self.nodes[n].y + self.nodes[n].height
    }

    fn next_left_contour(&self, n: usize) -> Option<usize> {
        let node = &self.nodes[n];
        node.children.first().copied().or(node.left_thread)
    }

    fn next_right_contour(&self, n: usize) -> Option<usize> {
        let node = &self.nodes[n];
        node.children.last().copied().or(node.right_thread)
    }

    fn set_extremes(&mut self, n: usize) {
        let ends = (
            self.nodes[n].children.first().copied(),
            self.nodes[n].children.last().copied(),
        );
        let (first, last) = match ends {
            (Some(f), Some(l)) => (f, l),
            _ => {
                let node = &mut self.nodes[n];
                node.extreme_left = n;
                node.extreme_right = n;
                node.mod_sum_left = 0.0;
                node.mod_sum_right = 0.0;
                return;
            }
        };
        let (el, ml) = (
            self.nodes[first].extreme_left,
            self.nodes[first].mod_sum_left,
        );
        let (er, mr) = (
            self.nodes[last].extreme_right,
            self.nodes[last].mod_sum_right,
        );
        let node = &mut self.nodes[n];
        node.extreme_left = el;
        node.mod_sum_left = ml;
        node.extreme_right = er;
        node.mod_sum_right = mr;
    }

    fn distribute_extra(&mut self, parent: usize, i: usize, sibling: usize, distance: f64) {
        if sibling + 1 == i {
            return;
        }
        let span = (i - sibling) as f64;
        let step = distance / span;
        let next = self.nodes[parent].children[sibling + 1];
        let cur = self.nodes[parent].children[i];
        self.nodes[next].shift += step;
        self.nodes[cur].shift -= step;
        self.nodes[cur].change -= distance - step;
    }

    fn move_subtree(&mut self, parent: usize, i: usize, sibling: usize, distance: f64) {
        let child = self.nodes[parent].children[i];
        let c = &mut self.nodes[child];
        c.modifier += distance;
        c.mod_sum_left += distance;
        c.mod_sum_right += distance;
        self.distribute_extra(parent, i, sibling, distance);
    }

    fn set_left_thread(&mut self, parent: usize, i: usize, cl: usize, mod_sum_cl: f64) {
        let first = self.nodes[parent].children[0];
        let cur = self.nodes[parent].children[i];
        let li = self.nodes[first].extreme_left;
        self.nodes[li].left_thread = Some(cl);
        let diff = mod_sum_cl - self.nodes[cl].modifier - self.nodes[first].mod_sum_left;
        self.nodes[li].modifier += diff;
        self.nodes[li].preliminary -= diff;
        let (el, ml) = (self.nodes[cur].extreme_left, self.nodes[cur].mod_sum_left);
        self.nodes[first].extreme_left = el;
        self.nodes[first].mod_sum_left = ml;
    }

    fn set_right_thread(&mut self, parent: usize, i: usize, sr: usize, mod_sum_sr: f64) {
        let prev = self.nodes[parent].children[i - 1];
        let cur = self.nodes[parent].children[i];
        let ri = self.nodes[cur].extreme_right;
        self.nodes[ri].right_thread = Some(sr);
        let diff = mod_sum_sr - self.nodes[sr].modifier - self.nodes[cur].mod_sum_right;
        self.nodes[ri].modifier += diff;
        self.nodes[ri].preliminary -= diff;
        let (er, mr) = (
            self.nodes[prev].extreme_right,
            self.nodes[prev].mod_sum_right,
        );
        self.nodes[cur].extreme_right = er;
        self.nodes[cur].mod_sum_right = mr;
    }

    fn separate(&mut self, parent: usize, i: usize, bounds: &[Bound], head: usize) {
        let mut bound = head;
        let first_right = self.nodes[parent].children[i - 1];
        let first_left = self.nodes[parent].children[i];
        let mut sr = Some(first_right);
        let mut mod_sum_sr = self.nodes[first_right].modifier;
        let mut cl = Some(first_left);
        let mut mod_sum_cl = self.nodes[first_left].modifier;

        while let (Some(r), Some(l)) = (sr, cl) {
            // `advanceBound`.
            let y = self.bottom(r);
            while let Some(next) = bounds[bound].next {
                if y > bounds[bound].low_y {
                    bound = next;
                } else {
                    break;
                }
            }
            let distance = mod_sum_sr + self.nodes[r].preliminary + self.nodes[r].width
                - (mod_sum_cl + self.nodes[l].preliminary);
            if distance > 0.0 {
                mod_sum_cl += distance;
                self.move_subtree(parent, i, bounds[bound].index, distance);
            }
            // `stepContours`.
            let sy = self.bottom(r);
            let cy = self.bottom(l);
            if sy <= cy {
                sr = self.next_right_contour(r);
                if let Some(s) = sr {
                    mod_sum_sr += self.nodes[s].modifier;
                }
            }
            if sy >= cy {
                cl = self.next_left_contour(l);
                if let Some(c) = cl {
                    mod_sum_cl += self.nodes[c].modifier;
                }
            }
        }

        match (sr, cl) {
            (None, Some(c)) => self.set_left_thread(parent, i, c, mod_sum_cl),
            (Some(s), None) => self.set_right_thread(parent, i, s, mod_sum_sr),
            _ => {}
        }
    }

    /// `positionRoot`, for a node with children.
    fn position_root(&mut self, n: usize) {
        let (Some(&f), Some(&l)) = (
            self.nodes[n].children.first(),
            self.nodes[n].children.last(),
        ) else {
            return;
        };
        let (first, last) = (&self.nodes[f], &self.nodes[l]);
        let p =
            (first.preliminary + first.modifier + last.preliminary + last.modifier + last.width)
                / 2.0
                - self.nodes[n].width / 2.0;
        self.nodes[n].preliminary = p;
    }

    fn add_child_spacing(&mut self, n: usize) {
        let mut d = 0.0;
        let mut mod_sum_delta = 0.0;
        for k in 0..self.nodes[n].children.len() {
            let c = self.nodes[n].children[k];
            d += self.nodes[c].shift;
            mod_sum_delta += d + self.nodes[c].change;
            self.nodes[c].modifier += mod_sum_delta;
        }
    }

    /// `layoutContourTree`: the final `x` of every node of the tree under `root`.
    pub(crate) fn layout(&mut self, root: usize) {
        let mut post_order = Vec::new();
        let mut collect = vec![root];
        while let Some(current) = collect.pop() {
            post_order.push(current);
            collect.extend(self.nodes[current].children.iter().copied());
        }

        let mut bounds: Vec<Bound> = Vec::new();
        for &n in post_order.iter().rev() {
            if self.nodes[n].children.is_empty() {
                self.set_extremes(n);
                continue;
            }
            bounds.clear();
            // `updateBoundList`, with the list as indexes into `bounds`.
            let update =
                |bounds: &mut Vec<Bound>, min_y: f64, index: usize, head: Option<usize>| {
                    let mut cur = head;
                    while let Some(c) = cur {
                        if min_y >= bounds[c].low_y {
                            cur = bounds[c].next;
                        } else {
                            break;
                        }
                    }
                    bounds.push(Bound {
                        low_y: min_y,
                        index,
                        next: cur,
                    });
                    bounds.len() - 1
                };
            let first = self.nodes[n].children[0];
            let el = self.nodes[first].extreme_left;
            let mut bound = update(&mut bounds, self.bottom(el), 0, None);
            for i in 1..self.nodes[n].children.len() {
                let child = self.nodes[n].children[i];
                let min_y = self.bottom(self.nodes[child].extreme_right);
                self.separate(n, i, &bounds, bound);
                bound = update(&mut bounds, min_y, i, Some(bound));
            }
            self.position_root(n);
            self.set_extremes(n);
        }

        let mut walk = vec![(root, 0.0)];
        while let Some((n, mod_sum)) = walk.pop() {
            let next_mod = mod_sum + self.nodes[n].modifier;
            self.nodes[n].x = self.nodes[n].preliminary + next_mod;
            self.add_child_spacing(n);
            for &c in self.nodes[n].children.iter().rev() {
                walk.push((c, next_mod));
            }
        }
    }
}
