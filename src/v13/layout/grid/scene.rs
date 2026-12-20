//! Ports `packages/layout-grid/src/scene.ts` (Mermaid 13.0.0): what the router routes around,
//! the placed boxes of every node and group and every group's title, as one list with the group
//! each sits in. A title's box is its text with `TITLE_ROOM` about it, as far as it is inside
//! its group.

use std::collections::HashMap;

use super::edges::Rect;
use crate::v13::core::layout::types::{
    LayoutGraph, LayoutModelGroup, LayoutModelNode, Point, Size,
};
use crate::v13::core::svg::escape::{js_max, js_min};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Node,
    Group,
    Title,
}

/// `SceneBox`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SceneBox {
    pub r: Rect,
    pub kind: Kind,
    /// The index of the group around it; -1 at the top level. A title's is its own group.
    pub parent: isize,
}

/// `Scene`.
pub(crate) struct Scene<'g> {
    /// Groups from the outermost in, then titles, then nodes.
    pub boxes: Vec<SceneBox>,
    /// A node's or a group's index in `boxes`, by id.
    pub at: HashMap<&'g str, usize>,
    /// The nodes and groups directly in each container, the top level (-1) first.
    pub children: Vec<(isize, Vec<usize>)>,
    /// The index of each titled group's title, by the group's index.
    pub titles: Vec<Option<usize>>,
    /// The titled groups, in the order their titles were added.
    pub titled: Vec<usize>,
}

/// The room a route keeps from a group's title (v12's label clearance).
const TITLE_ROOM: f64 = 6.0;

/// `titleWall`.
fn title_wall(t: Rect, g: Rect) -> Rect {
    Rect {
        x0: js_max(g.x0, t.x0 - TITLE_ROOM),
        y0: js_max(g.y0, t.y0 - TITLE_ROOM),
        x1: js_min(g.x1, t.x1 + TITLE_ROOM),
        y1: js_min(g.y1, t.y1 + TITLE_ROOM),
    }
}

/// `rectAt`.
pub(crate) fn rect_at(p: Point, s: Size) -> Rect {
    Rect {
        x0: p.x - s.width / 2.0,
        y0: p.y - s.height / 2.0,
        x1: p.x + s.width / 2.0,
        y1: p.y + s.height / 2.0,
    }
}

pub(crate) fn node_rect(b: &LayoutModelNode) -> Rect {
    rect_at(
        Point { x: b.x, y: b.y },
        Size {
            width: b.width,
            height: b.height,
        },
    )
}

pub(crate) fn group_rect(b: &LayoutModelGroup) -> Rect {
    rect_at(
        Point { x: b.x, y: b.y },
        Size {
            width: b.width,
            height: b.height,
        },
    )
}

/// `buildScene`: the scene of a placed graph. `by_depth` is the groups' indices from the
/// outermost in (stable); `nodes` and `groups` are the placed boxes by index.
pub(crate) fn build_scene<'g>(
    graph: &'g LayoutGraph,
    nodes: &[LayoutModelNode],
    groups: &[LayoutModelGroup],
    by_depth: &[usize],
    is_group: &HashMap<&'g str, usize>,
) -> Scene<'g> {
    let total = graph.nodes.len() + 2 * graph.groups.len();
    let mut s = Scene {
        boxes: Vec::with_capacity(total),
        at: HashMap::with_capacity(graph.nodes.len() + graph.groups.len()),
        children: vec![(-1, Vec::new())],
        titles: Vec::new(),
        titled: Vec::new(),
    };
    let mut child_of: HashMap<isize, usize> = HashMap::new();
    child_of.insert(-1, 0);
    let mut add = |s: &mut Scene<'g>, id: &'g str, kind: Kind, r: Rect, parent: Option<&str>| {
        // A parent that is no group is the top level, as in placement.
        let up: isize = match parent {
            Some(p) if is_group.contains_key(p) => s.at[p] as isize,
            _ => -1,
        };
        let i = s.boxes.len();
        if kind == Kind::Title {
            s.titles[up as usize] = Some(i);
            s.titled.push(up as usize);
        } else {
            s.at.insert(id, i);
            let c = child_of[&up];
            s.children[c].1.push(i);
            if kind == Kind::Group {
                child_of.insert(i as isize, s.children.len());
                s.children.push((i as isize, Vec::new()));
            }
        }
        s.boxes.push(SceneBox {
            r,
            kind,
            parent: up,
        });
        s.titles.push(None);
    };
    for &gi in by_depth {
        let g = &graph.groups[gi];
        add(
            &mut s,
            &g.id,
            Kind::Group,
            group_rect(&groups[gi]),
            g.parent.as_deref(),
        );
    }
    for &gi in by_depth {
        let g = &graph.groups[gi];
        let Some(t) = g.title else { continue };
        let text = rect_at(groups[gi].title, t);
        let own = s.boxes[s.at[g.id.as_str()]].r;
        add(
            &mut s,
            &g.id,
            Kind::Title,
            title_wall(text, own),
            Some(&g.id),
        );
    }
    for (ni, n) in graph.nodes.iter().enumerate() {
        add(
            &mut s,
            &n.id,
            Kind::Node,
            node_rect(&nodes[ni]),
            n.parent.as_deref(),
        );
    }
    s
}

/// `around`: the groups around box `i`, innermost first.
pub(crate) fn around(scene: &Scene<'_>, i: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut p = scene.boxes[i].parent;
    while p >= 0 {
        out.push(p as usize);
        p = scene.boxes[p as usize].parent;
    }
    out
}
