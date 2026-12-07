//! A port of graphlib's `Graph` (dagre-d3-es 7.0.14), with JavaScript
//! object iteration order everywhere.

use super::jsmap::{Id, JsMap};

const GRAPH_NODE: &str = "\u{0}";
const DEFAULT_EDGE_NAME: &str = "\u{0}";
const EDGE_KEY_DELIM: char = '\u{1}';

/// graphlib's `edgeObj`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EdgeObj {
    pub v: Id,
    pub w: Id,
    pub name: Option<Id>,
}

impl EdgeObj {
    pub fn new(v: &Id, w: &Id, name: Option<&Id>) -> Self {
        EdgeObj {
            v: v.clone(),
            w: w.clone(),
            name: name.cloned(),
        }
    }
}

fn edge_id(directed: bool, v: &str, w: &str, name: Option<&str>) -> String {
    let (v, w) = if !directed && v > w { (w, v) } else { (v, w) };
    let mut s = String::with_capacity(v.len() + w.len() + 4);
    s.push_str(v);
    s.push(EDGE_KEY_DELIM);
    s.push_str(w);
    s.push(EDGE_KEY_DELIM);
    s.push_str(name.unwrap_or(DEFAULT_EDGE_NAME));
    s
}

#[derive(Clone)]
pub(crate) struct Graph<N, E> {
    directed: bool,
    multigraph: bool,
    compound: bool,
    default_node: fn(&Id) -> N,
    default_edge: fn() -> E,
    nodes: JsMap<N>,
    parent: JsMap<Id>,
    children: JsMap<JsMap<()>>,
    in_: JsMap<JsMap<EdgeObj>>,
    preds: JsMap<JsMap<u32>>,
    out: JsMap<JsMap<EdgeObj>>,
    sucs: JsMap<JsMap<u32>>,
    edge_objs: JsMap<EdgeObj>,
    edge_labels: JsMap<E>,
}

fn increment(map: &mut JsMap<u32>, k: &Id) {
    *map.entry_or_insert_with(k, || 0) += 1;
}

fn decrement(map: &mut JsMap<u32>, k: &Id) {
    if let Some(c) = map.get_mut(k) {
        *c -= 1;
        if *c == 0 {
            map.remove(k);
        }
    }
}

impl<N, E> Graph<N, E> {
    pub fn new(
        directed: bool,
        multigraph: bool,
        compound: bool,
        default_node: fn(&Id) -> N,
        default_edge: fn() -> E,
    ) -> Self {
        let mut children = JsMap::new();
        if compound {
            children.insert(Id::from(GRAPH_NODE), JsMap::new());
        }
        Graph {
            directed,
            multigraph,
            compound,
            default_node,
            default_edge,
            nodes: JsMap::new(),
            parent: JsMap::new(),
            children,
            in_: JsMap::new(),
            preds: JsMap::new(),
            out: JsMap::new(),
            sucs: JsMap::new(),
            edge_objs: JsMap::new(),
            edge_labels: JsMap::new(),
        }
    }

    pub fn is_directed(&self) -> bool {
        self.directed
    }

    pub fn is_multigraph(&self) -> bool {
        self.multigraph
    }

    pub fn is_compound(&self) -> bool {
        self.compound
    }

    pub fn set_default_node(&mut self, f: fn(&Id) -> N) {
        self.default_node = f;
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edge_objs.len()
    }

    pub fn nodes(&self) -> Vec<Id> {
        self.nodes.keys()
    }

    pub fn node_iter(&self) -> impl Iterator<Item = (&Id, &N)> {
        self.nodes.iter()
    }

    pub fn sources(&self) -> Vec<Id> {
        self.nodes
            .keys()
            .into_iter()
            .filter(|v| self.in_.get(v).is_none_or(JsMap::is_empty))
            .collect()
    }

    pub fn sinks(&self) -> Vec<Id> {
        self.nodes
            .keys()
            .into_iter()
            .filter(|v| self.out.get(v).is_none_or(JsMap::is_empty))
            .collect()
    }

    /// `setNode(v)`: adds `v` with the default label, if it is missing.
    pub fn ensure_node(&mut self, v: &Id) {
        if self.nodes.contains_key(v) {
            return;
        }
        let label = (self.default_node)(v);
        self.add_node(v, label);
    }

    /// `setNode(v, value)`.
    pub fn set_node(&mut self, v: &Id, value: N) {
        if let Some(n) = self.nodes.get_mut(v) {
            *n = value;
            return;
        }
        self.add_node(v, value);
    }

    fn add_node(&mut self, v: &Id, value: N) {
        self.nodes.insert(v.clone(), value);
        if self.compound {
            self.parent.insert(v.clone(), Id::from(GRAPH_NODE));
            self.children.insert(v.clone(), JsMap::new());
            self.children
                .get_mut(GRAPH_NODE)
                .unwrap()
                .insert(v.clone(), ());
        }
        self.in_.insert(v.clone(), JsMap::new());
        self.preds.insert(v.clone(), JsMap::new());
        self.out.insert(v.clone(), JsMap::new());
        self.sucs.insert(v.clone(), JsMap::new());
    }

    pub fn node(&self, v: &str) -> Option<&N> {
        self.nodes.get(v)
    }

    pub fn node_mut(&mut self, v: &str) -> Option<&mut N> {
        self.nodes.get_mut(v)
    }

    /// `g.node(v)` for a node that must exist.
    pub fn n(&self, v: &str) -> &N {
        self.nodes
            .get(v)
            .unwrap_or_else(|| panic!("dagre: no node {v:?}"))
    }

    pub fn n_mut(&mut self, v: &str) -> &mut N {
        self.nodes
            .get_mut(v)
            .unwrap_or_else(|| panic!("dagre: no node {v:?}"))
    }

    pub fn has_node(&self, v: &str) -> bool {
        self.nodes.contains_key(v)
    }

    pub fn remove_node(&mut self, v: &str) {
        if !self.nodes.contains_key(v) {
            return;
        }
        self.nodes.remove(v);
        if self.compound {
            self.remove_from_parents_child_list(v);
            self.parent.remove(v);
            for child in self.children(Some(v)) {
                self.set_parent(&child, None);
            }
            self.children.remove(v);
        }
        for e in self.in_.get(v).map(JsMap::keys).unwrap_or_default() {
            self.remove_edge_by_id(&e);
        }
        self.in_.remove(v);
        self.preds.remove(v);
        for e in self.out.get(v).map(JsMap::keys).unwrap_or_default() {
            self.remove_edge_by_id(&e);
        }
        self.out.remove(v);
        self.sucs.remove(v);
    }

    /// `setParent(v, parent)`; `None` moves `v` to the root.
    pub fn set_parent(&mut self, v: &Id, parent: Option<&Id>) {
        assert!(self.compound, "Cannot set parent in a non-compound graph");
        let parent = match parent {
            None => Id::from(GRAPH_NODE),
            Some(p) => {
                let mut ancestor = Some(p.clone());
                while let Some(a) = ancestor {
                    assert!(
                        *a != **v,
                        "Setting {p} as parent of {v} would create a cycle"
                    );
                    ancestor = self.parent(&a);
                }
                self.ensure_node(p);
                p.clone()
            }
        };
        self.ensure_node(v);
        self.remove_from_parents_child_list(v);
        self.parent.insert(v.clone(), parent.clone());
        self.children
            .get_mut(&parent)
            .unwrap()
            .insert(v.clone(), ());
    }

    fn remove_from_parents_child_list(&mut self, v: &str) {
        if let Some(p) = self.parent.get(v).cloned() {
            if let Some(c) = self.children.get_mut(&p) {
                c.remove(v);
            }
        }
    }

    pub fn parent(&self, v: &str) -> Option<Id> {
        if !self.compound {
            return None;
        }
        self.parent.get(v).filter(|p| &***p != GRAPH_NODE).cloned()
    }

    /// `children(v)`; `None` lists the root's children. A missing node
    /// gives an empty list.
    pub fn children(&self, v: Option<&str>) -> Vec<Id> {
        let v = v.unwrap_or(GRAPH_NODE);
        if self.compound {
            self.children.get(v).map(JsMap::keys).unwrap_or_default()
        } else if v == GRAPH_NODE {
            self.nodes()
        } else {
            Vec::new()
        }
    }

    pub fn child_count(&self, v: &str) -> usize {
        if self.compound {
            self.children.get(v).map_or(0, JsMap::len)
        } else {
            0
        }
    }

    pub fn predecessors(&self, v: &str) -> Vec<Id> {
        self.preds.get(v).map(JsMap::keys).unwrap_or_default()
    }

    pub fn successors(&self, v: &str) -> Vec<Id> {
        self.sucs.get(v).map(JsMap::keys).unwrap_or_default()
    }

    pub fn first_successor(&self, v: &str) -> Option<Id> {
        self.sucs.get(v)?.iter().next().map(|(k, _)| k.clone())
    }

    pub fn first_predecessor(&self, v: &str) -> Option<Id> {
        self.preds.get(v)?.iter().next().map(|(k, _)| k.clone())
    }

    /// `_.union(predecessors, successors)`.
    pub fn neighbors(&self, v: &str) -> Vec<Id> {
        let mut out = self.predecessors(v);
        for s in self.successors(v) {
            if !out.contains(&s) {
                out.push(s);
            }
        }
        out
    }

    pub fn edges(&self) -> Vec<EdgeObj> {
        self.edge_objs.values().cloned().collect()
    }

    pub fn edge_iter(&self) -> impl Iterator<Item = (&EdgeObj, &E)> {
        self.edge_objs.values().zip(self.edge_labels.values())
    }

    /// `setEdge(v, w, value, name)`; `value: None` keeps an existing label.
    pub fn set_edge(&mut self, v: &Id, w: &Id, name: Option<&Id>, value: Option<E>) {
        let id = edge_id(self.directed, v, w, name.map(|n| &**n));
        if let Some(l) = self.edge_labels.get_mut(&id) {
            if let Some(value) = value {
                *l = value;
            }
            return;
        }
        assert!(
            name.is_none() || self.multigraph,
            "Cannot set a named edge when isMultigraph = false"
        );
        self.ensure_node(v);
        self.ensure_node(w);
        let label = value.unwrap_or_else(|| (self.default_edge)());
        let id = Id::from(id);
        self.edge_labels.insert(id.clone(), label);
        let (v, w) = if !self.directed && v > w {
            (w, v)
        } else {
            (v, w)
        };
        let obj = EdgeObj {
            v: v.clone(),
            w: w.clone(),
            name: name.filter(|n| !n.is_empty()).cloned(),
        };
        increment(self.preds.get_mut(w).unwrap(), v);
        increment(self.sucs.get_mut(v).unwrap(), w);
        self.in_.get_mut(w).unwrap().insert(id.clone(), obj.clone());
        self.out.get_mut(v).unwrap().insert(id.clone(), obj.clone());
        self.edge_objs.insert(id, obj);
    }

    pub fn set_edge_obj(&mut self, e: &EdgeObj, value: Option<E>) {
        self.set_edge(&e.v, &e.w, e.name.as_ref(), value);
    }

    fn obj_id(&self, e: &EdgeObj) -> String {
        edge_id(self.directed, &e.v, &e.w, e.name.as_deref())
    }

    pub fn edge(&self, e: &EdgeObj) -> Option<&E> {
        self.edge_labels.get(&self.obj_id(e))
    }

    pub fn edge_mut(&mut self, e: &EdgeObj) -> Option<&mut E> {
        let id = self.obj_id(e);
        self.edge_labels.get_mut(&id)
    }

    /// `g.edge(e)` for an edge that must exist.
    pub fn e(&self, e: &EdgeObj) -> &E {
        self.edge(e).expect("dagre: missing edge")
    }

    pub fn e_mut(&mut self, e: &EdgeObj) -> &mut E {
        self.edge_mut(e).expect("dagre: missing edge")
    }

    pub fn edge_vw(&self, v: &str, w: &str, name: Option<&str>) -> Option<&E> {
        self.edge_labels.get(&edge_id(self.directed, v, w, name))
    }

    pub fn edge_vw_mut(&mut self, v: &str, w: &str, name: Option<&str>) -> Option<&mut E> {
        let id = edge_id(self.directed, v, w, name);
        self.edge_labels.get_mut(&id)
    }

    pub fn has_edge(&self, v: &str, w: &str, name: Option<&str>) -> bool {
        self.edge_labels
            .contains_key(&edge_id(self.directed, v, w, name))
    }

    pub fn remove_edge(&mut self, e: &EdgeObj) -> Option<E> {
        let id = self.obj_id(e);
        self.remove_edge_by_id(&id)
    }

    pub fn remove_edge_vw(&mut self, v: &str, w: &str, name: Option<&str>) -> Option<E> {
        let id = edge_id(self.directed, v, w, name);
        self.remove_edge_by_id(&id)
    }

    fn remove_edge_by_id(&mut self, id: &str) -> Option<E> {
        let obj = self.edge_objs.remove(id)?;
        let label = self.edge_labels.remove(id);
        decrement(self.preds.get_mut(&obj.w).unwrap(), &obj.v);
        decrement(self.sucs.get_mut(&obj.v).unwrap(), &obj.w);
        self.in_.get_mut(&obj.w).unwrap().remove(id);
        self.out.get_mut(&obj.v).unwrap().remove(id);
        label
    }

    /// `inEdges(v, u)`.
    pub fn in_edges(&self, v: &str, u: Option<&str>) -> Vec<EdgeObj> {
        let Some(m) = self.in_.get(v) else {
            return Vec::new();
        };
        m.values()
            .filter(|e| u.is_none_or(|u| &*e.v == u))
            .cloned()
            .collect()
    }

    /// `outEdges(v, w)`.
    pub fn out_edges(&self, v: &str, w: Option<&str>) -> Vec<EdgeObj> {
        let Some(m) = self.out.get(v) else {
            return Vec::new();
        };
        m.values()
            .filter(|e| w.is_none_or(|w| &*e.w == w))
            .cloned()
            .collect()
    }

    pub fn node_edges(&self, v: &str) -> Vec<EdgeObj> {
        let mut out = self.in_edges(v, None);
        out.extend(self.out_edges(v, None));
        out
    }
}
