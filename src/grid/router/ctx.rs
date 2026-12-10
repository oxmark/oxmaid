//! The read-only routing inputs (`GridLayoutResult` and `LayoutData`),
//! indexed by node and container number.

use super::geom::{rect_for, Rect};
use super::types::*;
use crate::grid::hash::HashMap;

/// A container: a group's node index, or [`Ctx::root`].
pub(crate) type Cid = usize;

pub(crate) struct NodeInfo {
    pub rect: Rect,
    pub is_group: bool,
    /// `parentId ?? ROOT_CONTAINER_ID` as a container.
    pub parent: Cid,
    /// Whether `parentId` is set.
    pub has_parent: bool,
    pub title: Option<RouterRect>,
    pub has_xy: bool,
}

pub(crate) struct ItemInfo {
    pub container: Cid,
    pub cell_left: f64,
    pub cell_top: f64,
    pub cell_width: f64,
    pub cell_height: f64,
    pub left_corridor_x: f64,
    pub right_corridor_x: f64,
    pub top_corridor_y: f64,
    pub bottom_corridor_y: f64,
}

pub(crate) struct ContainerInfo {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub vertical_corridors: Vec<f64>,
    pub horizontal_corridors: Vec<f64>,
}

pub(crate) struct Ctx<'a> {
    pub nodes: &'a [GridNode],
    pub info: Vec<NodeInfo>,
    pub by_id: HashMap<&'a str, usize>,
    /// Non-helper children by container (`childrenByParent`).
    pub children: Vec<Vec<usize>>,
    pub containers: Vec<Option<ContainerInfo>>,
    pub items: Vec<Option<ItemInfo>>,
    /// `itemMeta` keys in insertion order.
    pub item_order: Vec<usize>,
    pub self_loop_labels: HashMap<&'a str, GridLabelSpanRequirement>,
}

impl<'a> Ctx<'a> {
    pub(crate) fn new(
        nodes: &'a [GridNode],
        containers: &[GridContainerLayoutMeta],
        items: &[GridItemLayoutMeta],
        self_loop_labels: &'a [(String, GridLabelSpanRequirement)],
    ) -> Ctx<'a> {
        let n = nodes.len();
        let mut by_id = HashMap::with_capacity_and_hasher(n, Default::default());
        for (i, node) in nodes.iter().enumerate() {
            by_id.entry(node.id.as_str()).or_insert(i);
        }
        let resolve = |id: &str| -> Cid {
            if id == ROOT_CONTAINER_ID {
                n
            } else {
                by_id.get(id).copied().unwrap_or(n + 1)
            }
        };
        let info: Vec<NodeInfo> = nodes
            .iter()
            .map(|node| NodeInfo {
                rect: rect_for(node.x, node.y, node.width, node.height),
                is_group: node.is_group,
                parent: node.parent_id.as_deref().map_or(n, resolve),
                has_parent: node.parent_id.is_some(),
                title: node.group_title_rect,
                has_xy: node.x.is_some() && node.y.is_some(),
            })
            .collect();
        let mut children = vec![Vec::new(); n + 2];
        for (i, node) in nodes.iter().enumerate() {
            if !node.is_edge_label {
                children[info[i].parent].push(i);
            }
        }
        let mut cinfo: Vec<Option<ContainerInfo>> = (0..n + 2).map(|_| None).collect();
        for c in containers {
            let id = resolve(&c.id);
            cinfo[id] = Some(ContainerInfo {
                left: c.left,
                top: c.top,
                width: c.width,
                height: c.height,
                vertical_corridors: c.vertical_corridors.clone(),
                horizontal_corridors: c.horizontal_corridors.clone(),
            });
        }
        let mut item_info: Vec<Option<ItemInfo>> = (0..n).map(|_| None).collect();
        let mut item_order = Vec::new();
        for item in items {
            let Some(&i) = by_id.get(item.id.as_str()) else {
                continue;
            };
            if item_info[i].is_none() {
                item_order.push(i);
            }
            item_info[i] = Some(ItemInfo {
                container: resolve(&item.container_id),
                cell_left: item.cell_left,
                cell_top: item.cell_top,
                cell_width: item.cell_width,
                cell_height: item.cell_height,
                left_corridor_x: item.left_corridor_x,
                right_corridor_x: item.right_corridor_x,
                top_corridor_y: item.top_corridor_y,
                bottom_corridor_y: item.bottom_corridor_y,
            });
        }
        let mut labels = HashMap::default();
        for (id, req) in self_loop_labels {
            labels.insert(id.as_str(), *req);
        }
        Ctx {
            nodes,
            info,
            by_id,
            children,
            containers: cinfo,
            items: item_info,
            item_order,
            self_loop_labels: labels,
        }
    }

    /// The root container.
    #[inline]
    pub(crate) fn root(&self) -> Cid {
        self.nodes.len()
    }

    /// The container id string.
    pub(crate) fn cid_str(&self, c: Cid) -> &str {
        if c < self.nodes.len() {
            &self.nodes[c].id
        } else if c == self.nodes.len() {
            ROOT_CONTAINER_ID
        } else {
            "?"
        }
    }

    /// The node backing a container, if any (`forest.nodeById.get(id)`).
    #[inline]
    pub(crate) fn node(&self, c: Cid) -> Option<usize> {
        (c < self.nodes.len()).then_some(c)
    }

    #[inline]
    pub(crate) fn rect(&self, i: usize) -> Rect {
        self.info[i].rect
    }

    #[inline]
    pub(crate) fn title(&self, i: usize) -> Option<RouterRect> {
        self.info[i].title
    }

    #[inline]
    pub(crate) fn is_group(&self, i: usize) -> bool {
        self.info[i].is_group
    }

    /// `isAncestorGroup(ancestor, node)`.
    pub(crate) fn is_ancestor_group(&self, ancestor: usize, node: usize) -> bool {
        let n = self.nodes.len();
        let mut current = node;
        let mut steps = 0;
        while self.info[current].has_parent {
            let parent = self.info[current].parent;
            if parent == ancestor {
                return true;
            }
            if parent >= n || steps > n {
                return false;
            }
            steps += 1;
            current = parent;
        }
        false
    }

    /// `containerChain(node)`: the containers from the node's parent up to
    /// the root.
    pub(crate) fn container_chain(&self, node: usize) -> Vec<Cid> {
        let n = self.nodes.len();
        let mut chain = Vec::new();
        let mut current = self.info[node].parent;
        let mut seen = Vec::new();
        loop {
            chain.push(current);
            if current == n {
                break;
            }
            if seen.contains(&current) {
                break;
            }
            seen.push(current);
            current = if current < n {
                self.info[current].parent
            } else {
                n
            };
        }
        chain
    }
}
