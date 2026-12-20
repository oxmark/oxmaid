//! Ports `packages/layout-tidy-tree/src/groups.ts` (Mermaid 13.0.0): group boxes, the nesting
//! hierarchy, boundary padding, the separation of overlapping sibling groups, and titles placed
//! as core places them (D285).
//!
//! Ids are keys ([`Key`]): node `i`, group `g`. The TS reads a box it never set in a few corner
//! cases (an empty group nested in a way no pass reaches) and throws; here that is the same
//! message as a [`LayoutError`].

use super::direction::{direction_spec, Rect};
use super::forest::Forest;
use crate::v13::core::layout::types::{
    Dir, LayoutError, LayoutGraph, LayoutGroup, LayoutModelGroup, Point, Side,
};
use crate::v13::core::svg::escape::{js_max, js_min};
use std::collections::HashMap;

/// A node or a group, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Node(usize),
    Group(usize),
}

/// The TS `TypeError` on reading `prop` of a box it never set.
pub(crate) fn unread(prop: &str) -> LayoutError {
    LayoutError::new(format!(
        "Cannot read properties of undefined (reading '{prop}')"
    ))
}

/// `GroupHierarchy`.
pub(crate) struct Hierarchy<'g> {
    /// `byId`: group id to index.
    pub by_id: HashMap<&'g str, usize>,
    /// Every node's and group's key, by id.
    pub keys: HashMap<&'g str, Key>,
    anc_group: Vec<Vec<usize>>,
    anc_node: Vec<Vec<usize>>,
    /// The groups, deepest first.
    pub inner_first: Vec<usize>,
}

impl<'g> Hierarchy<'g> {
    /// `ancestors.get(id)`.
    pub(crate) fn ancestors(&self, k: Key) -> &[usize] {
        match k {
            Key::Node(i) => &self.anc_node[i],
            Key::Group(g) => &self.anc_group[g],
        }
    }

    /// `byId.get(id)`, for a parent id.
    pub(crate) fn group(&self, id: Option<&str>) -> Option<usize> {
        id.and_then(|p| self.by_id.get(p).copied())
    }
}

/// Every node's and group's box, by key.
pub(crate) struct Boxes {
    nodes: usize,
    v: Vec<Option<Rect>>,
}

impl Boxes {
    pub(crate) fn new(nodes: usize, groups: usize) -> Boxes {
        Boxes {
            nodes,
            v: vec![None; nodes + groups],
        }
    }

    fn at(&self, k: Key) -> usize {
        match k {
            Key::Node(i) => i,
            Key::Group(g) => self.nodes + g,
        }
    }

    pub(crate) fn get(&self, k: Key) -> Option<Rect> {
        self.v[self.at(k)]
    }

    pub(crate) fn set(&mut self, k: Key, r: Rect) {
        let i = self.at(k);
        self.v[i] = Some(r);
    }

    /// A node's box (every node has one once placed).
    pub(crate) fn node(&self, i: usize) -> Rect {
        self.v[i].unwrap_or_default()
    }

    /// Every box set.
    pub(crate) fn all(&self) -> impl Iterator<Item = &Rect> {
        self.v.iter().flatten()
    }
}

/// `collectAncestors`.
fn collect_ancestors(
    start: Option<&str>,
    graph: &LayoutGraph,
    by_id: &HashMap<&str, usize>,
) -> Vec<usize> {
    let mut chain: Vec<usize> = Vec::new();
    let mut cur = start;
    while let Some(g) = cur.and_then(|c| by_id.get(c).copied()) {
        if chain.contains(&g) {
            break;
        }
        chain.push(g);
        cur = graph.groups[g].parent.as_deref();
    }
    chain
}

/// `buildGroupHierarchy`.
pub(crate) fn build_group_hierarchy<'g>(
    graph: &'g LayoutGraph,
    node_index: &HashMap<&'g str, usize>,
) -> Hierarchy<'g> {
    let mut by_id: HashMap<&str, usize> = HashMap::with_capacity(graph.groups.len());
    for (i, g) in graph.groups.iter().enumerate() {
        by_id.insert(&g.id, i);
    }
    let mut keys: HashMap<&str, Key> = HashMap::with_capacity(graph.nodes.len() + by_id.len());
    for (&id, &i) in node_index {
        keys.insert(id, Key::Node(i));
    }
    for (&id, &g) in &by_id {
        keys.insert(id, Key::Group(g));
    }
    let anc_group: Vec<Vec<usize>> = graph
        .groups
        .iter()
        .map(|g| collect_ancestors(g.parent.as_deref(), graph, &by_id))
        .collect();
    let anc_node: Vec<Vec<usize>> = graph
        .nodes
        .iter()
        .map(|n| collect_ancestors(n.parent.as_deref(), graph, &by_id))
        .collect();
    let mut inner_first: Vec<usize> = (0..graph.groups.len()).collect();
    inner_first.sort_by(|&a, &b| anc_group[b].len().cmp(&anc_group[a].len()).then(a.cmp(&b)));
    Hierarchy {
        by_id,
        keys,
        anc_group,
        anc_node,
        inner_first,
    }
}

fn pad_of(group: &LayoutGroup, side: Side) -> f64 {
    match side {
        Side::Top => group.padding.top,
        Side::Right => group.padding.right,
        Side::Bottom => group.padding.bottom,
        Side::Left => group.padding.left,
    }
}

/// `groupBoundaryDepthGap`: the depth an edge from node `parent` to node `child` needs to
/// leave and enter group boundaries.
pub(crate) fn group_boundary_depth_gap(
    graph: &LayoutGraph,
    h: &Hierarchy<'_>,
    parent: usize,
    child: usize,
    direction: Dir,
    spacing_node: f64,
) -> f64 {
    let spec = direction_spec(direction);
    let parent_set = h.ancestors(Key::Node(parent));
    let child_set = h.ancestors(Key::Node(child));
    let mut total = 0.0;
    for g in parent_set {
        if !child_set.contains(g) {
            total += pad_of(&graph.groups[*g], spec.exit_port);
        }
    }
    for g in child_set {
        if !parent_set.contains(g) {
            total += pad_of(&graph.groups[*g], spec.entry_port);
        }
    }
    if total > 0.0 {
        total + spacing_node
    } else {
        0.0
    }
}

fn merge_rect(target: &mut [Option<Rect>], g: usize, rect: Rect) {
    match &mut target[g] {
        None => target[g] = Some(rect),
        Some(e) => {
            e.x0 = js_min(e.x0, rect.x0);
            e.y0 = js_min(e.y0, rect.y0);
            e.x1 = js_max(e.x1, rect.x1);
            e.y1 = js_max(e.y1, rect.y1);
        }
    }
}

/// `WidenMode`: which way a group box widens when its title is wider than its members.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WidenMode {
    Symmetric,
    Right,
    Left,
}

/// `computeGroupWidenModes`, one per group; `None` for `TB` and `BT` (every group symmetric).
pub(crate) fn compute_group_widen_modes(
    graph: &LayoutGraph,
    h: &Hierarchy<'_>,
    orientation: Option<Dir>,
    side: Option<&[i8]>,
) -> Option<Vec<WidenMode>> {
    match orientation {
        Some(Dir::TB | Dir::BT) => return None,
        Some(d) => {
            let mode = if d == Dir::LR {
                WidenMode::Right
            } else {
                WidenMode::Left
            };
            return Some(vec![mode; graph.groups.len()]);
        }
        None => {}
    }
    let mut mask = vec![0u8; graph.groups.len()];
    for idx in 0..graph.nodes.len() {
        let bit = match side.map_or(0, |s| s[idx]) {
            1 => 1,
            -1 => 2,
            _ => 4,
        };
        for &g in h.ancestors(Key::Node(idx)) {
            mask[g] |= bit;
        }
    }
    Some(
        mask.into_iter()
            .map(|m| match m {
                1 => WidenMode::Right,
                2 => WidenMode::Left,
                _ => WidenMode::Symmetric,
            })
            .collect(),
    )
}

fn widen_of(widen: Option<&[WidenMode]>, g: usize) -> WidenMode {
    widen.map_or(WidenMode::Symmetric, |w| w[g])
}

/// `wrapContent`.
fn wrap_content(group: &LayoutGroup, content: Rect, mode: WidenMode) -> Rect {
    let pad = group.padding;
    let mut x0 = content.x0 - pad.left;
    let mut x1 = content.x1 + pad.right;
    let min_width = group.title.map_or(0.0, |t| t.width) + pad.left + pad.right;
    let deficit = min_width - (x1 - x0);
    if deficit > 0.0 {
        match mode {
            WidenMode::Right => x1 += deficit,
            WidenMode::Left => x0 -= deficit,
            WidenMode::Symmetric => {
                x0 -= deficit / 2.0;
                x1 += deficit / 2.0;
            }
        }
    }
    Rect {
        x0,
        y0: content.y0 - pad.top,
        x1,
        y1: content.y1 + pad.bottom,
    }
}

/// The state the group-box passes share (`GroupBoxBuildState`).
struct Build<'a, 'g> {
    graph: &'g LayoutGraph,
    h: &'a Hierarchy<'g>,
    boxes: &'a mut Boxes,
    content: Vec<Option<Rect>>,
    widen: Option<&'a [WidenMode]>,
}

impl Build<'_, '_> {
    /// `closeGroupBox`.
    fn close(&mut self, g: usize, inner: Rect, mode: WidenMode) -> Rect {
        let group = &self.graph.groups[g];
        let rect = wrap_content(group, inner, mode);
        self.boxes.set(Key::Group(g), rect);
        if let Some(p) = self.parent_of(g) {
            merge_rect(&mut self.content, p, rect);
        }
        rect
    }

    /// The group's parent group, when it is another group of the graph.
    fn parent_of(&self, g: usize) -> Option<usize> {
        let group = &self.graph.groups[g];
        match group.parent.as_deref() {
            Some(p) if p != group.id => self.h.by_id.get(p).copied(),
            _ => None,
        }
    }

    /// `placeHostEmptyGroups`, with `place` as a loop over an explicit stack.
    fn place_host_empty_groups(
        &mut self,
        host: usize,
        nested: &[usize],
    ) -> Result<(), LayoutError> {
        let host_content = self.content[host].ok_or_else(|| unread("x0"))?;
        let left = widen_of(self.widen, host) == WidenMode::Left;
        let spacing = self.graph.spacing.node;
        // This host's empty groups by parent (`None`: a parent outside the list).
        let mut in_list = vec![false; self.graph.groups.len()];
        for &g in nested {
            in_list[g] = true;
        }
        let mut kids: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
        for &g in nested {
            let key = self
                .h
                .group(self.graph.groups[g].parent.as_deref())
                .filter(|&p| in_list[p]);
            kids.entry(key).or_default().push(g);
        }
        struct Frame {
            g: usize,
            x: f64,
            y0: f64,
            y: f64,
            next: usize,
        }
        let frame = |g: usize, edge_x: f64, top: f64, graph: &LayoutGraph| {
            let pad = graph.groups[g].padding;
            let y0 = top + pad.top;
            Frame {
                g,
                x: edge_x + if left { -pad.right } else { pad.left },
                y0,
                y: y0,
                next: 0,
            }
        };
        let roots = kids.get(&None).cloned().unwrap_or_default();
        let mut y = host_content.y1 + spacing;
        for root in roots {
            let edge_x = if left {
                host_content.x1
            } else {
                host_content.x0
            };
            let mut stack = vec![frame(root, edge_x, y, self.graph)];
            let mut done = Rect::default();
            while let Some(top) = stack.last_mut() {
                let children = kids.get(&Some(top.g));
                if let Some(&c) = children.and_then(|c| c.get(top.next)) {
                    top.next += 1;
                    let (x, ty) = (top.x, top.y);
                    stack.push(frame(c, x, ty, self.graph));
                    continue;
                }
                let Some(f) = stack.pop() else { break };
                let inner = self.content[f.g].unwrap_or(Rect {
                    x0: f.x,
                    y0: f.y0,
                    x1: f.x,
                    y1: f.y0,
                });
                let mode = if left {
                    WidenMode::Left
                } else {
                    WidenMode::Right
                };
                let rect = wrap_content(&self.graph.groups[f.g], inner, mode);
                self.boxes.set(Key::Group(f.g), rect);
                if let Some(p) = self.parent_of(f.g) {
                    merge_rect(&mut self.content, p, rect);
                }
                match stack.last_mut() {
                    Some(parent) => parent.y = rect.y1 + spacing,
                    None => done = rect,
                }
            }
            y = js_max(y, done.y1 + spacing);
        }
        Ok(())
    }

    /// `placeNestedEmptyGroups`: lays out the empty groups inside a populated one, and returns
    /// the others.
    fn place_nested_empty_groups(
        &mut self,
        empty: &[usize],
        populated: &[bool],
    ) -> Result<Vec<usize>, LayoutError> {
        let mut top_empty = Vec::new();
        let mut by_host: Vec<(usize, Vec<usize>)> = Vec::new();
        for &g in empty {
            let host = self
                .h
                .ancestors(Key::Group(g))
                .iter()
                .copied()
                .find(|&a| populated[a]);
            match host {
                None => top_empty.push(g),
                Some(h) => match by_host.iter_mut().find(|(k, _)| *k == h) {
                    Some((_, list)) => list.push(g),
                    None => by_host.push((h, vec![g])),
                },
            }
        }
        if by_host.is_empty() {
            return Ok(top_empty);
        }
        for (host, nested) in &by_host {
            self.place_host_empty_groups(*host, nested)?;
        }
        for i in 0..self.h.inner_first.len() {
            let g = self.h.inner_first[i];
            if populated[g] {
                let inner = self.content[g].ok_or_else(|| unread("x0"))?;
                self.close(g, inner, widen_of(self.widen, g));
            }
        }
        Ok(top_empty)
    }
}

/// `computePopulatedGroups`: boxes the groups that hold nodes (and the empty ones inside
/// them); returns the content boxes and the empty groups left.
fn compute_populated_groups<'a, 'g>(
    graph: &'g LayoutGraph,
    h: &'a Hierarchy<'g>,
    boxes: &'a mut Boxes,
    widen: Option<&'a [WidenMode]>,
) -> Result<(Build<'a, 'g>, Vec<usize>), LayoutError> {
    let mut content: Vec<Option<Rect>> = vec![None; graph.groups.len()];
    for (i, n) in graph.nodes.iter().enumerate() {
        if let Some(p) = h.group(n.parent.as_deref()) {
            merge_rect(&mut content, p, boxes.node(i));
        }
    }
    let mut b = Build {
        graph,
        h,
        boxes,
        content,
        widen,
    };
    let mut populated = vec![false; graph.groups.len()];
    let mut empty = Vec::new();
    for i in 0..h.inner_first.len() {
        let g = h.inner_first[i];
        let Some(inner) = b.content[g] else {
            empty.push(g);
            continue;
        };
        populated[g] = true;
        b.close(g, inner, widen_of(widen, g));
    }
    let top_empty = if empty.is_empty() {
        empty
    } else {
        b.place_nested_empty_groups(&empty, &populated)?
    };
    Ok((b, top_empty))
}

/// `populateAllGroupBoxes`: every group's box, the empty ones below everything else.
pub(crate) fn populate_all_group_boxes(
    graph: &LayoutGraph,
    h: &Hierarchy<'_>,
    boxes: &mut Boxes,
    widen: Option<&[WidenMode]>,
) -> Result<(), LayoutError> {
    if graph.groups.is_empty() {
        return Ok(());
    }
    let spacing = graph.spacing.node;
    let (mut b, empty) = compute_populated_groups(graph, h, boxes, widen)?;
    if empty.is_empty() {
        return Ok(());
    }
    // `emptyGroupStartY`.
    let mut bottom = f64::NEG_INFINITY;
    for r in b.boxes.all() {
        if r.y1 > bottom {
            bottom = r.y1;
        }
    }
    let mut cursor = if bottom == f64::NEG_INFINITY {
        0.0
    } else {
        bottom + spacing
    };
    let mut is_empty = vec![false; graph.groups.len()];
    for &g in &empty {
        is_empty[g] = true;
        let pad_top = graph.groups[g].padding.top;
        let inner = b.content[g].unwrap_or(Rect {
            x0: 0.0,
            y0: cursor + pad_top,
            x1: 0.0,
            y1: cursor + pad_top,
        });
        let rect = b.close(g, inner, WidenMode::Symmetric);
        cursor = js_max(cursor, rect.y1 + spacing);
    }
    for i in 0..h.inner_first.len() {
        let g = h.inner_first[i];
        if !is_empty[g] {
            let inner = b.content[g].ok_or_else(|| unread("x0"))?;
            b.close(g, inner, widen_of(widen, g));
        }
    }
    Ok(())
}

/// `collectSubtreeNodes`.
fn collect_subtree_nodes(forest: &Forest, root: usize) -> Vec<usize> {
    let mut result = Vec::new();
    let mut stack = vec![root];
    while let Some(u) = stack.pop() {
        result.push(u);
        stack.extend(forest.children[u].iter().copied());
    }
    result
}

/// `subtreeGroupSet`, in insertion order.
fn subtree_group_set(h: &Hierarchy<'_>, members: &[usize], excluded: &[usize]) -> Vec<usize> {
    let mut seen = vec![false; h.anc_group.len()];
    let mut groups = Vec::new();
    for &idx in members {
        for &g in h.ancestors(Key::Node(idx)) {
            if !excluded.contains(&g) && !seen[g] {
                seen[g] = true;
                groups.push(g);
            }
        }
    }
    groups
}

struct Span {
    across_start: f64,
    across_end: f64,
    depth_start: f64,
    depth_end: f64,
}

/// `GroupSeparationContext`.
pub(crate) struct Sep<'a, 'g> {
    pub graph: &'g LayoutGraph,
    pub forest: &'a Forest,
    pub h: &'a Hierarchy<'g>,
    pub centres: &'a mut [Point],
    pub boxes: &'a mut Boxes,
    pub across_y: bool,
    pub widen: Option<&'a [WidenMode]>,
}

struct SubtreeInfo {
    members: Vec<usize>,
    groups: Vec<usize>,
}

fn exclusive(a: &[usize], b: &[usize]) -> Vec<usize> {
    a.iter().copied().filter(|g| !b.contains(g)).collect()
}

fn across_bounds(r: Rect, across_y: bool) -> (f64, f64) {
    if across_y {
        (r.y0, r.y1)
    } else {
        (r.x0, r.x1)
    }
}

const OVERLAP_EPS: f64 = 1e-6;

fn boxes_overlap(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 - OVERLAP_EPS
        && b.x0 < a.x1 - OVERLAP_EPS
        && a.y0 < b.y1 - OVERLAP_EPS
        && b.y0 < a.y1 - OVERLAP_EPS
}

impl Sep<'_, '_> {
    fn recompute(&mut self) -> Result<(), LayoutError> {
        compute_populated_groups(self.graph, self.h, self.boxes, self.widen).map(|_| ())
    }

    fn measure_subtree_span(&self, members: &[usize], extra: &[usize]) -> Span {
        let mut s = Span {
            across_start: f64::INFINITY,
            across_end: f64::NEG_INFINITY,
            depth_start: f64::INFINITY,
            depth_end: f64::NEG_INFINITY,
        };
        let ay = self.across_y;
        let mut take = |r: Rect| {
            let (a0, a1, d0, d1) = if ay {
                (r.y0, r.y1, r.x0, r.x1)
            } else {
                (r.x0, r.x1, r.y0, r.y1)
            };
            if a0 < s.across_start {
                s.across_start = a0;
            }
            if a1 > s.across_end {
                s.across_end = a1;
            }
            if d0 < s.depth_start {
                s.depth_start = d0;
            }
            if d1 > s.depth_end {
                s.depth_end = d1;
            }
        };
        for &idx in members {
            take(self.boxes.node(idx));
        }
        for &g in extra {
            if let Some(r) = self.boxes.get(Key::Group(g)) {
                take(r);
            }
        }
        s
    }

    fn translate_nodes(&mut self, members: &[usize], dx: f64, dy: f64) {
        for &idx in members {
            let c = self.centres[idx];
            let b = self.boxes.node(idx);
            self.centres[idx] = Point {
                x: c.x + dx,
                y: c.y + dy,
            };
            self.boxes.set(
                Key::Node(idx),
                Rect {
                    x0: b.x0 + dx,
                    y0: b.y0 + dy,
                    x1: b.x1 + dx,
                    y1: b.y1 + dy,
                },
            );
        }
    }

    fn shift_nodes(&mut self, members: &[usize], delta: f64) {
        if self.across_y {
            self.translate_nodes(members, 0.0, delta);
        } else {
            self.translate_nodes(members, delta, 0.0);
        }
    }

    /// `pairSeparationDelta`.
    fn pair_separation_delta(&self, left: &SubtreeInfo, right: &SubtreeInfo) -> (f64, Vec<usize>) {
        let only_left = exclusive(&left.groups, &right.groups);
        let only_right = exclusive(&right.groups, &left.groups);
        if only_left.is_empty() && only_right.is_empty() {
            return (0.0, Vec::new());
        }
        let l = self.measure_subtree_span(&left.members, &only_left);
        let r = self.measure_subtree_span(&right.members, &only_right);
        if l.depth_end <= r.depth_start || r.depth_end <= l.depth_start {
            return (0.0, Vec::new());
        }
        let gap = self.graph.spacing.node;
        if l.across_start >= r.across_end + gap {
            return (0.0, Vec::new());
        }
        let delta = js_max(0.0, l.across_end + gap - r.across_start);
        (delta, if delta > 0.0 { only_left } else { Vec::new() })
    }

    /// `separateSiblingList`.
    fn separate_sibling_list(
        &mut self,
        siblings: &[usize],
        excluded: &[usize],
    ) -> Result<bool, LayoutError> {
        if siblings.len() < 2 {
            return Ok(false);
        }
        let infos: Vec<SubtreeInfo> = siblings
            .iter()
            .map(|&s| {
                let members = collect_subtree_nodes(self.forest, s);
                let groups = subtree_group_set(self.h, &members, excluded);
                SubtreeInfo { members, groups }
            })
            .collect();
        let mut shifted = false;
        for j in 1..siblings.len() {
            // `requiredShiftForSibling`.
            let mut required = 0.0;
            let mut blocking: Vec<usize> = Vec::new();
            for info in &infos[..j] {
                let (delta, left_only) = self.pair_separation_delta(info, &infos[j]);
                if delta <= 0.0 {
                    continue;
                }
                for g in left_only {
                    if !blocking.contains(&g) {
                        blocking.push(g);
                    }
                }
                if delta > required {
                    required = delta;
                }
            }
            if required <= 0.0 {
                continue;
            }
            shifted = true;
            for info in &infos[j..] {
                if !info.groups.iter().any(|g| blocking.contains(g)) {
                    self.shift_nodes(&info.members, required);
                }
            }
            self.recompute()?;
        }
        Ok(shifted)
    }

    fn recenter_node(&mut self, id: usize, kids: &[usize]) {
        let c = self.centres[id];
        let mut min_pos = f64::INFINITY;
        let mut max_pos = f64::NEG_INFINITY;
        for &k in kids {
            let p = self.centres[k];
            let coord = if self.across_y { p.y } else { p.x };
            if coord < min_pos {
                min_pos = coord;
            }
            if coord > max_pos {
                max_pos = coord;
            }
        }
        let target = (min_pos + max_pos) / 2.0;
        let delta = target - if self.across_y { c.y } else { c.x };
        if delta == 0.0 {
            return;
        }
        let b = self.boxes.node(id);
        if self.across_y {
            self.centres[id] = Point { x: c.x, y: target };
            self.boxes.set(
                Key::Node(id),
                Rect {
                    x0: b.x0,
                    y0: b.y0 + delta,
                    x1: b.x1,
                    y1: b.y1 + delta,
                },
            );
        } else {
            self.centres[id] = Point { x: target, y: c.y };
            self.boxes.set(
                Key::Node(id),
                Rect {
                    x0: b.x0 + delta,
                    y0: b.y0,
                    x1: b.x1 + delta,
                    y1: b.y1,
                },
            );
        }
    }

    /// `exitingShiftForChild`.
    fn exiting_shift_for_child(&self, parent: usize, child: usize, sign: f64) -> f64 {
        let parent_anc = self.h.ancestors(Key::Node(parent));
        let child_anc = self.h.ancestors(Key::Node(child));
        let exited = exclusive(parent_anc, child_anc);
        if exited.is_empty() {
            return 0.0;
        }
        let subtree = collect_subtree_nodes(self.forest, child);
        let subtree_groups = subtree_group_set(self.h, &subtree, &[]);
        let exiting: Vec<usize> = exited
            .into_iter()
            .filter(|g| !subtree_groups.contains(g))
            .collect();
        if exiting.is_empty() {
            return 0.0;
        }
        // `enteringHorizontalPadding`.
        let mut enter_pad = 0.0;
        for g in exclusive(child_anc, parent_anc) {
            let p = self.graph.groups[g].padding;
            enter_pad += if sign == 1.0 { p.left } else { p.right };
        }
        let child_box = self.boxes.node(child);
        let clearance = self.graph.spacing.node + enter_pad;
        let mut shift = 0.0;
        for g in exiting {
            if let Some(g_box) = self.boxes.get(Key::Group(g)) {
                let overflow = if sign == 1.0 {
                    g_box.x1 + clearance - child_box.x0
                } else {
                    child_box.x1 - (g_box.x0 - clearance)
                };
                shift = js_max(shift, overflow);
            }
        }
        shift
    }

    /// `clearExitedGroupsHorizontally`.
    fn clear_exited_groups_horizontally(
        &mut self,
        orientation: Option<Dir>,
        side: Option<&[i8]>,
    ) -> Result<(), LayoutError> {
        if matches!(orientation, Some(Dir::TB | Dir::BT)) {
            return Ok(());
        }
        let forest = self.forest;
        let mut stack: Vec<usize> = forest.roots.iter().rev().copied().collect();
        while let Some(u) = stack.pop() {
            let kids = &forest.children[u];
            for &v in kids {
                // `horizontalEdgeSign`.
                let sign = match orientation {
                    Some(Dir::LR) => 1.0,
                    Some(Dir::RL) => -1.0,
                    _ => {
                        if side.is_some_and(|s| s[v] == -1) {
                            -1.0
                        } else {
                            1.0
                        }
                    }
                };
                let shift = self.exiting_shift_for_child(u, v, sign);
                if shift > 0.0 {
                    let subtree = collect_subtree_nodes(forest, v);
                    self.translate_nodes(&subtree, sign * shift, 0.0);
                    self.recompute()?;
                }
            }
            stack.extend(kids.iter().rev().copied());
        }
        Ok(())
    }

    fn is_nested_pair(&self, a: Key, b: Key) -> bool {
        let contains = |item: Key, g: Key| match g {
            Key::Group(g) => self.h.ancestors(item).contains(&g),
            Key::Node(_) => false,
        };
        contains(a, b) || contains(b, a)
    }

    /// `highestDisjointAncestor`.
    fn highest_disjoint_ancestor(&self, item: Key, other: Key) -> Option<usize> {
        let other_anc = self.h.ancestors(other);
        let mut top = None;
        for &anc in self.h.ancestors(item) {
            if other_anc.contains(&anc) || other == Key::Group(anc) {
                break;
            }
            top = Some(anc);
        }
        top
    }

    fn group_member_indices(&self, g: usize) -> Vec<usize> {
        (0..self.graph.nodes.len())
            .filter(|&i| self.h.ancestors(Key::Node(i)).contains(&g))
            .collect()
    }

    /// `collectSameScopeSubtree`.
    fn collect_same_scope_subtree(&self, root: usize, exclude: Option<usize>) -> Vec<usize> {
        let allowed = self.h.ancestors(Key::Node(root));
        let mut result = Vec::new();
        let mut stack = vec![root];
        while let Some(u) = stack.pop() {
            if Some(u) == exclude {
                continue;
            }
            result.push(u);
            for &c in &self.forest.children[u] {
                if self
                    .h
                    .ancestors(Key::Node(c))
                    .iter()
                    .all(|g| allowed.contains(g))
                {
                    stack.push(c);
                }
            }
        }
        result
    }

    fn apply_overlap_shift(&mut self, mover: &[usize], delta: f64) -> Result<bool, LayoutError> {
        if delta <= 0.0 {
            return Ok(false);
        }
        self.shift_nodes(mover, delta);
        self.recompute()?;
        Ok(true)
    }

    /// `shiftNodePastBlocker`.
    fn shift_node_past_blocker(
        &mut self,
        mover_idx: usize,
        other: Key,
        other_end: f64,
        exclude: Option<usize>,
    ) -> Result<bool, LayoutError> {
        let top = self.highest_disjoint_ancestor(Key::Node(mover_idx), other);
        let (mover, mover_start) = match top {
            Some(g) => {
                let r = self
                    .boxes
                    .get(Key::Group(g))
                    .ok_or_else(|| unread(if self.across_y { "y0" } else { "x0" }))?;
                (
                    self.group_member_indices(g),
                    across_bounds(r, self.across_y).0,
                )
            }
            None => {
                let mover = self.collect_same_scope_subtree(mover_idx, exclude);
                let mut min_start = f64::INFINITY;
                for &idx in &mover {
                    let (start, _) = across_bounds(self.boxes.node(idx), self.across_y);
                    if start < min_start {
                        min_start = start;
                    }
                }
                (mover, min_start)
            }
        };
        self.apply_overlap_shift(&mover, other_end + self.graph.spacing.node - mover_start)
    }

    /// `shiftGroupPair`.
    fn shift_group_pair(&mut self, g1: usize, g2: usize) -> Result<bool, LayoutError> {
        let top1 = self
            .highest_disjoint_ancestor(Key::Group(g1), Key::Group(g2))
            .unwrap_or(g1);
        let top2 = self
            .highest_disjoint_ancestor(Key::Group(g2), Key::Group(g1))
            .unwrap_or(g2);
        let m1 = self.group_member_indices(top1);
        let m2 = self.group_member_indices(top2);
        if m1.is_empty() && m2.is_empty() {
            return Ok(false);
        }
        let prop = if self.across_y { "y0" } else { "x0" };
        let b1 = self
            .boxes
            .get(Key::Group(top1))
            .ok_or_else(|| unread(prop))?;
        let b2 = self
            .boxes
            .get(Key::Group(top2))
            .ok_or_else(|| unread(prop))?;
        let (s1, e1) = across_bounds(b1, self.across_y);
        let (s2, e2) = across_bounds(b2, self.across_y);
        let move_second = !m2.is_empty() && (m1.is_empty() || s2 >= s1);
        let gap = self.graph.spacing.node;
        let (mover, delta) = if move_second {
            (m2, e1 + gap - s2)
        } else {
            (m1, e2 + gap - s1)
        };
        self.apply_overlap_shift(&mover, delta)
    }

    fn resolve_group_pair_overlap(&mut self) -> Result<bool, LayoutError> {
        let populated: Vec<usize> = (0..self.graph.groups.len())
            .filter(|&g| self.boxes.get(Key::Group(g)).is_some())
            .collect();
        for (i, &g1) in populated.iter().enumerate() {
            let Some(b1) = self.boxes.get(Key::Group(g1)) else {
                continue;
            };
            for &g2 in &populated[i + 1..] {
                let Some(b2) = self.boxes.get(Key::Group(g2)) else {
                    continue;
                };
                if self.is_nested_pair(Key::Group(g1), Key::Group(g2)) || !boxes_overlap(b1, b2) {
                    continue;
                }
                if self.shift_group_pair(g1, g2)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn resolve_node_group_overlap(&mut self) -> Result<bool, LayoutError> {
        for ni in 0..self.graph.nodes.len() {
            let node_box = self.boxes.node(ni);
            for g in 0..self.graph.groups.len() {
                let Some(g_box) = self.boxes.get(Key::Group(g)) else {
                    continue;
                };
                if self.is_nested_pair(Key::Node(ni), Key::Group(g))
                    || !boxes_overlap(node_box, g_box)
                {
                    continue;
                }
                let (_, g_end) = across_bounds(g_box, self.across_y);
                if self.shift_node_past_blocker(ni, Key::Group(g), g_end, None)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn resolve_node_pair_overlap(&mut self) -> Result<bool, LayoutError> {
        let n = self.graph.nodes.len();
        for i in 0..n {
            for j in i + 1..n {
                let bi = self.boxes.node(i);
                let bj = self.boxes.node(j);
                if !boxes_overlap(bi, bj) {
                    continue;
                }
                let (si, ei) = across_bounds(bi, self.across_y);
                let (sj, ej) = across_bounds(bj, self.across_y);
                let moved = if sj >= si {
                    self.shift_node_past_blocker(j, Key::Node(i), ei, Some(i))?
                } else {
                    self.shift_node_past_blocker(i, Key::Node(j), ej, Some(j))?
                };
                if moved {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn clear_non_nested_overlaps(&mut self) -> Result<(), LayoutError> {
        let max_passes = (self.graph.nodes.len() + self.graph.groups.len() + 1) * 4;
        for _ in 0..max_passes {
            if self.resolve_group_pair_overlap()? {
                continue;
            }
            if self.resolve_node_group_overlap()? {
                continue;
            }
            if self.resolve_node_pair_overlap()? {
                continue;
            }
            return Ok(());
        }
        Ok(())
    }

    /// `separateOverlappingGroups`: pulls apart sibling subtrees (and the trees of the forest)
    /// whose groups would overlap across the flow, then centres their parents again.
    pub(crate) fn separate_overlapping_groups(
        &mut self,
        orientation: Option<Dir>,
        side: Option<&[i8]>,
    ) -> Result<(), LayoutError> {
        if self.graph.groups.is_empty() {
            return Ok(());
        }
        self.recompute()?;
        self.clear_exited_groups_horizontally(orientation, side)?;

        let (forest, h) = (self.forest, self.h);
        // `postOrderNodes`.
        let mut order = Vec::new();
        let mut stack: Vec<usize> = forest.roots.iter().rev().copied().collect();
        while let Some(u) = stack.pop() {
            order.push(u);
            stack.extend(forest.children[u].iter().copied());
        }
        order.reverse();

        for u in order {
            let kids = &forest.children[u];
            if kids.len() < 2 {
                continue;
            }
            let excluded = h.ancestors(Key::Node(u));
            match side {
                Some(side) if forest.parent[u].is_none() => {
                    let right: Vec<usize> =
                        kids.iter().copied().filter(|&c| side[c] == 1).collect();
                    let left: Vec<usize> =
                        kids.iter().copied().filter(|&c| side[c] == -1).collect();
                    self.separate_sibling_list(&right, excluded)?;
                    self.separate_sibling_list(&left, excluded)?;
                }
                _ => {
                    if self.separate_sibling_list(kids, excluded)? {
                        self.recenter_node(u, kids);
                        self.recompute()?;
                    }
                }
            }
        }

        self.separate_sibling_list(&forest.roots, &[])?;
        self.clear_non_nested_overlaps()
    }
}

/// `groupTitlePoint`: the title's place, as core's `titlePosition` puts it.
fn group_title_point(group: &LayoutGroup, rect: Rect) -> Point {
    let is_bottom = group.title_position.is_some_and(|t| t.low());
    let align = group.title_position.map_or(0, |t| t.align()) as f64;
    let drop = if is_bottom {
        group.padding.bottom
    } else {
        group.padding.top
    } / 2.0;
    let inset = if align < 0.0 {
        group.padding.left
    } else {
        group.padding.right
    };
    let reach = (rect.x1 - rect.x0) / 2.0 - inset - group.title.map_or(0.0, |t| t.width) / 2.0;
    Point {
        x: (rect.x0 + rect.x1) / 2.0 + align * reach,
        y: if is_bottom {
            rect.y1 - drop
        } else {
            rect.y0 + drop
        },
    }
}

/// `buildModelGroups`: the model's groups, shifted by `(dx, dy)`.
pub(crate) fn build_model_groups(
    graph: &LayoutGraph,
    boxes: &Boxes,
    dx: f64,
    dy: f64,
) -> Result<crate::v13::core::layout::types::IdMap<LayoutModelGroup>, LayoutError> {
    let mut groups = crate::v13::core::layout::types::IdMap::with_capacity(graph.groups.len());
    for (i, g) in graph.groups.iter().enumerate() {
        let raw = boxes.get(Key::Group(i)).ok_or_else(|| unread("x0"))?;
        let shifted = Rect {
            x0: raw.x0 + dx,
            y0: raw.y0 + dy,
            x1: raw.x1 + dx,
            y1: raw.y1 + dy,
        };
        groups.set(
            &g.id,
            LayoutModelGroup {
                x: (shifted.x0 + shifted.x1) / 2.0,
                y: (shifted.y0 + shifted.y1) / 2.0,
                width: shifted.x1 - shifted.x0,
                height: shifted.y1 - shifted.y0,
                title: group_title_point(g, shifted),
            },
        );
    }
    Ok(groups)
}
