//! `lanes.ts`: which groups are lanes, and the lane each node sits in.

use std::collections::{HashMap, HashSet};

use super::Node;

/// `buildLaneModel`: the lanes are the groups with no parent; a node's lane is the first
/// lane up its parent chain.
pub(crate) struct LaneModel {
    lanes: HashSet<String>,
    lane_of: HashMap<String, Option<String>>,
}

impl LaneModel {
    pub fn new(nodes: &[Node]) -> LaneModel {
        let mut by_id: HashMap<&str, &Node> = HashMap::with_capacity(nodes.len());
        for n in nodes {
            by_id.insert(n.id.as_str(), n);
        }
        let mut lanes = HashSet::new();
        for n in nodes {
            if n.is_group && n.parent_id.as_deref().is_none_or(str::is_empty) {
                lanes.insert(n.id.clone());
            }
        }
        let mut lane_of = HashMap::with_capacity(by_id.len());
        let mut seen: HashSet<&str> = HashSet::new();
        for (&id, node) in &by_id {
            seen.clear();
            seen.insert(id);
            let mut found = None;
            let mut current = node.parent_id.as_deref();
            while let Some(c) = current.filter(|c| !c.is_empty() && !seen.contains(c)) {
                if lanes.contains(c) {
                    found = Some(c.to_string());
                    break;
                }
                seen.insert(c);
                current = by_id.get(c).and_then(|n| n.parent_id.as_deref());
            }
            lane_of.insert(id.to_string(), found);
        }
        LaneModel { lanes, lane_of }
    }

    pub fn is_lane(&self, id: &str) -> bool {
        self.lanes.contains(id)
    }

    /// `laneIdOf`: null for lanes themselves, ids outside the nodes, and nodes in no lane.
    pub fn lane_id_of(&self, id: &str) -> Option<&str> {
        self.lane_of.get(id).and_then(|l| l.as_deref())
    }
}
