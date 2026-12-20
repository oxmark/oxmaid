//! Subgraph nesting as v12's `FlowDB.getData` reads it: `render/nesting.ts`.
//!
//! Which subgraph holds what, which ones are collapsed, how deep each cluster sits, which
//! direction a node flows in, and the palette order. Memberships that would make a subgraph
//! its own ancestor are dropped (D872), so both `sg_parent` and `parent_of` form a forest.

use std::cell::RefCell;
use std::collections::HashMap;

use super::parser::{FlowModel, FlowSubgraph};
use crate::v13::core::config::value::Value;
use crate::v13::core::layout::types::Dir;

/// `dirOf`: a direction name, any case, as a layout direction.
pub(crate) fn dir_of(d: Option<&str>) -> Option<Dir> {
    let d = d?;
    if d.len() != 2 {
        return None;
    }
    Some(match d.to_ascii_uppercase().as_str() {
        "TB" | "TD" => Dir::TB,
        "BT" => Dir::BT,
        "LR" => Dir::LR,
        "RL" => Dir::RL,
        _ => return None,
    })
}

/// `Nesting`.
pub(crate) struct Nesting<'m> {
    /// Subgraphs by id (the last of a repeated id, as a `Map` built in order keeps).
    pub subgraphs: HashMap<&'m str, &'m FlowSubgraph>,
    /// What a collapsed subgraph stands in for, mapped to it.
    pub collapsed_into: HashMap<String, String>,
    /// The subgraph a node or cluster is drawn in.
    pub parent_of: HashMap<String, String>,
    /// Each subgraph's place in source order (pre-order over the nesting forest).
    pub order: HashMap<String, usize>,
    root_dir: Dir,
    depth_memo: RefCell<HashMap<String, usize>>,
    dir_memo: RefCell<HashMap<String, Dir>>,
}

fn is_collapsed(subgraphs: &HashMap<&str, &FlowSubgraph>, id: &str) -> bool {
    subgraphs
        .get(id)
        .and_then(|sg| sg.metadata.as_ref())
        .is_some_and(|m| matches!(m.get("view"), Some(Value::Str(s)) if s == "collapsed"))
}

impl<'m> Nesting<'m> {
    /// `nesting(model, rootDir)`.
    pub(crate) fn new(model: &'m FlowModel, root_dir: Dir) -> Self {
        let mut subgraphs: HashMap<&str, &FlowSubgraph> = HashMap::new();
        for sg in &model.subgraphs {
            subgraphs.insert(sg.id.as_str(), sg);
        }
        let sg_parent = build_sg_parent(model, &subgraphs);
        let collapsed_into = collapsed(model, &subgraphs, &sg_parent);
        let parent_of = build_parent_of(model, &collapsed_into, &subgraphs, &sg_parent);
        let order = palette_order(model, &sg_parent);
        Nesting {
            subgraphs,
            collapsed_into,
            parent_of,
            order,
            root_dir,
            depth_memo: RefCell::new(HashMap::new()),
            dir_memo: RefCell::new(HashMap::new()),
        }
    }

    pub(crate) fn is_collapsed(&self, id: &str) -> bool {
        is_collapsed(&self.subgraphs, id)
    }

    /// The chain of ids from `id` up to the first memoised one (or a root), and that value.
    /// `None` in the second place when the walk reached a root, the chain's last id.
    fn chain<T: Clone>(&self, id: &str, memo: &HashMap<String, T>) -> (Vec<String>, Option<T>) {
        let mut chain = Vec::new();
        let mut x = id.to_string();
        loop {
            if let Some(v) = memo.get(&x) {
                return (chain, Some(v.clone()));
            }
            match self.parent_of.get(&x) {
                None => {
                    chain.push(x);
                    return (chain, None);
                }
                Some(p) => {
                    chain.push(x);
                    x = p.clone();
                }
            }
        }
    }

    /// `depthOf`: how many clusters hold `id`.
    pub(crate) fn depth_of(&self, id: &str) -> usize {
        if self.parent_of.is_empty() {
            return 0;
        }
        let mut memo = self.depth_memo.borrow_mut();
        let (chain, found) = self.chain(id, &memo);
        let mut v = found.unwrap_or(0);
        let mut rest: &[String] = &chain;
        if found.is_none() {
            // The last of the chain is a root.
            if let Some((root, before)) = chain.split_last() {
                memo.insert(root.clone(), 0);
                rest = before;
            }
        }
        for c in rest.iter().rev() {
            v += 1;
            memo.insert(c.clone(), v);
        }
        v
    }

    /// `flowDir`: the direction `id` flows in: its nearest subgraph's own, else the diagram's.
    pub(crate) fn flow_dir(&self, id: &str) -> Dir {
        if self.parent_of.is_empty() {
            return self.root_dir;
        }
        let mut memo = self.dir_memo.borrow_mut();
        let (chain, found) = self.chain(id, &memo);
        let mut v = found.unwrap_or(self.root_dir);
        let mut rest: &[String] = &chain;
        if found.is_none() {
            if let Some((root, before)) = chain.split_last() {
                memo.insert(root.clone(), self.root_dir);
                rest = before;
            }
        }
        for c in rest.iter().rev() {
            let p = &self.parent_of[c];
            let own = dir_of(
                self.subgraphs
                    .get(p.as_str())
                    .and_then(|s| s.dir.as_deref()),
            );
            v = own.unwrap_or(v);
            memo.insert(c.clone(), v);
        }
        v
    }
}

/// True when `parent` is `child` itself or sits inside it.
fn would_create_cycle(child: &str, parent: &str, parents: &HashMap<String, String>) -> bool {
    let mut cur = Some(parent);
    let mut steps = 0usize;
    while let Some(c) = cur {
        if c == child {
            return true;
        }
        steps += 1;
        if steps > parents.len() + 1 {
            return true;
        }
        cur = parents.get(c).map(String::as_str);
    }
    false
}

fn build_sg_parent(
    model: &FlowModel,
    subgraphs: &HashMap<&str, &FlowSubgraph>,
) -> HashMap<String, String> {
    let mut sg_parent: HashMap<String, String> = HashMap::new();
    for sg in model.subgraphs.iter().rev() {
        for id in &sg.nodes {
            if subgraphs.contains_key(id.as_str()) && !would_create_cycle(id, &sg.id, &sg_parent) {
                sg_parent.insert(id.clone(), sg.id.clone());
            }
        }
    }
    sg_parent
}

fn build_parent_of(
    model: &FlowModel,
    collapsed_into: &HashMap<String, String>,
    subgraphs: &HashMap<&str, &FlowSubgraph>,
    sg_parent: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut parent_of = sg_parent.clone();
    for sg in model.subgraphs.iter().rev() {
        if collapsed_into.contains_key(&sg.id) || is_collapsed(subgraphs, &sg.id) {
            continue;
        }
        for id in &sg.nodes {
            if !subgraphs.contains_key(id.as_str()) {
                parent_of.insert(id.clone(), sg.id.clone());
            }
        }
    }
    parent_of
}

fn outer_collapsed<'a>(
    id: &'a str,
    subgraphs: &HashMap<&str, &FlowSubgraph>,
    sg_parent: &'a HashMap<String, String>,
) -> Option<&'a str> {
    let mut outer = is_collapsed(subgraphs, id).then_some(id);
    let mut p = sg_parent.get(id);
    while let Some(x) = p {
        if is_collapsed(subgraphs, x) {
            outer = Some(x.as_str());
        }
        p = sg_parent.get(x);
    }
    outer
}

fn collapsed(
    model: &FlowModel,
    subgraphs: &HashMap<&str, &FlowSubgraph>,
    sg_parent: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut into: HashMap<String, String> = HashMap::new();
    for sg in &model.subgraphs {
        let Some(outer) = outer_collapsed(&sg.id, subgraphs, sg_parent) else {
            continue;
        };
        let outer = outer.to_string();
        if sg.id != outer {
            into.insert(sg.id.clone(), outer.clone());
        }
        for id in &sg.nodes {
            if *id == outer {
                continue;
            }
            if subgraphs.contains_key(id.as_str()) && sg_parent.get(id) != Some(&sg.id) {
                continue;
            }
            into.insert(id.clone(), outer.clone());
        }
    }
    into
}

fn palette_order(model: &FlowModel, sg_parent: &HashMap<String, String>) -> HashMap<String, usize> {
    let mut order: HashMap<String, usize> = HashMap::new();
    let mut children_of: HashMap<&str, Vec<&str>> = HashMap::new();
    for sg in &model.subgraphs {
        if let Some(p) = sg_parent.get(&sg.id) {
            children_of
                .entry(p.as_str())
                .or_default()
                .push(sg.id.as_str());
        }
    }
    for sg in &model.subgraphs {
        if sg_parent.contains_key(&sg.id) {
            continue;
        }
        // Pre-order walk without recursion.
        let mut stack: Vec<&str> = vec![sg.id.as_str()];
        while let Some(id) = stack.pop() {
            if order.contains_key(id) {
                continue;
            }
            let n = order.len();
            order.insert(id.to_string(), n);
            if let Some(cs) = children_of.get(id) {
                for c in cs.iter().rev() {
                    stack.push(c);
                }
            }
        }
    }
    order
}
