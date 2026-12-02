//! `CrossHierarchyEdge`: one segment of a hierarchy-crossing edge, and the
//! `InternalProperties.CROSS_HIERARCHY_MAP` property that maps original edges
//! to their segments.

use crate::elk::layered::graph::{Arena, EdgeId, GraphId, PortId};
use crate::elk::layered::options::{NodeType, PortType};
use crate::elk::layered::props::{properties, Origin, OriginProp};

/// `CrossHierarchyEdge`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CrossHierarchyEdge {
    /// The edge used in the layered graph to compute a layout.
    pub new_edge: EdgeId,
    /// The layered graph in which the layout was computed.
    pub graph: GraphId,
    /// The flow direction: input (downwards) or output (upwards).
    pub ty: PortType,
}

impl CrossHierarchyEdge {
    /// `CrossHierarchyEdge(newEdge, graph, type)`.
    pub fn new(new_edge: EdgeId, graph: GraphId, ty: PortType) -> Self {
        CrossHierarchyEdge {
            new_edge,
            graph,
            ty,
        }
    }

    /// `getActualSource()`: the source, or the outer port of an external port dummy.
    pub fn actual_source(&self, a: &Arena) -> PortId {
        let src = a.source(self.new_edge);
        Self::actual(a, src)
    }

    /// `getActualTarget()`: the target, or the outer port of an external port dummy.
    pub fn actual_target(&self, a: &Arena) -> PortId {
        let tgt = a.target(self.new_edge);
        Self::actual(a, tgt)
    }

    fn actual(a: &Arena, p: PortId) -> PortId {
        let n = a.port_node(p);
        if a[n].ty == NodeType::ExternalPort {
            match a[n].props.get::<OriginProp>() {
                Some(Origin::Port(q)) => q,
                o => panic!("external port dummy without port origin: {o:?}"),
            }
        } else {
            p
        }
    }
}

/// `Multimap<LEdge, CrossHierarchyEdge>` (a Guava `HashMultimap`, which GWT
/// iterates in insertion order): keys and their values in insertion order.
#[derive(Clone, Debug, Default)]
pub(crate) struct CrossHierarchyMap {
    pub entries: Vec<(EdgeId, Vec<CrossHierarchyEdge>)>,
}

impl CrossHierarchyMap {
    /// `put(key, value)`.
    pub fn put(&mut self, key: EdgeId, value: CrossHierarchyEdge) {
        match self.entries.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(value),
            None => self.entries.push((key, vec![value])),
        }
    }

    /// `keySet()`.
    pub fn keys(&self) -> Vec<EdgeId> {
        self.entries.iter().map(|(k, _)| *k).collect()
    }

    /// `get(key)`.
    pub fn get(&self, key: EdgeId) -> Vec<CrossHierarchyEdge> {
        self.entries
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
}

properties! {
    /// `InternalProperties.CROSS_HIERARCHY_MAP`.
    CrossHierarchyMapProp: Option<CrossHierarchyMap> = None, "crossHierarchyMap";
}

#[cfg(test)]
pub(crate) use json::align_to_oracle;

#[cfg(test)]
mod json {
    use super::*;
    use crate::elk::json::Json;
    use crate::elk::layered::state::{DumpCx, JsonValue, LoadCx};

    const CLASS: &str = "org.eclipse.elk.alg.layered.compound.CrossHierarchyEdge";

    fn field<'a>(j: &'a Json, k: &str) -> Result<&'a Json, String> {
        j.get(k).ok_or_else(|| format!("expected {k} in {j}"))
    }

    impl JsonValue for CrossHierarchyEdge {
        fn from_json(j: &Json, cx: &LoadCx) -> Result<Self, String> {
            let f = field(j, "fields")?;
            Ok(CrossHierarchyEdge {
                new_edge: EdgeId::from_json(field(f, "newEdge")?, cx)?,
                graph: GraphId::from_json(field(f, "graph")?, cx)?,
                ty: PortType::from_json(field(f, "type")?, cx)?,
            })
        }
        fn to_json(&self, cx: &DumpCx) -> Json {
            Json::Obj(vec![
                ("obj".to_string(), Json::Str(CLASS.to_string())),
                ("objid".to_string(), Json::Num(cx.next_objid() as f64)),
                (
                    "fields".to_string(),
                    Json::Obj(vec![
                        ("newEdge".to_string(), self.new_edge.to_json(cx)),
                        ("graph".to_string(), self.graph.to_json(cx)),
                        ("type".to_string(), self.ty.to_json(cx)),
                    ]),
                ),
            ])
        }
    }

    impl JsonValue for CrossHierarchyMap {
        fn from_json(j: &Json, cx: &LoadCx) -> Result<Self, String> {
            let mut m = CrossHierarchyMap::default();
            for kv in field(j, "map")?.as_arr() {
                let kv = kv.as_arr();
                if kv.len() != 2 {
                    return Err(format!("expected a map entry, got {kv:?}"));
                }
                let key = EdgeId::from_json(&kv[0], cx)?;
                let values = field(&kv[1], "set")?
                    .as_arr()
                    .iter()
                    .map(|v| CrossHierarchyEdge::from_json(v, cx))
                    .collect::<Result<Vec<_>, _>>()?;
                m.entries.push((key, values));
            }
            Ok(m)
        }
        fn to_json(&self, cx: &DumpCx) -> Json {
            let entries = self
                .entries
                .iter()
                .map(|(k, vs)| {
                    let key = k.to_json(cx);
                    let set = Json::Arr(vs.iter().map(|v| v.to_json(cx)).collect());
                    Json::Arr(vec![key, Json::Obj(vec![("set".to_string(), set)])])
                })
                .collect();
            Json::Obj(vec![("map".to_string(), Json::Arr(entries))])
        }
    }

    /// Reorders the keys and value sets of the root graph's cross-hierarchy map
    /// like the oracle's `expected` state lists them (tests only). Java iterates
    /// its `HashMultimap` in identity-hash order, which only the oracle knows;
    /// `mine` is a dump of the arena, used to name its elements. Keys are matched
    /// by their ELK edge, values by their edge, graph and type.
    pub(crate) fn align_to_oracle(
        a: &mut Arena,
        root: GraphId,
        mine: &crate::elk::json::Json,
        expected: &crate::elk::json::Json,
    ) {
        use crate::elk::json::Json;
        fn map_of(state: &Json) -> Option<&[Json]> {
            Some(
                state
                    .get("graphs")?
                    .get("g0")?
                    .get("props")?
                    .get("crossHierarchyMap")?
                    .get("map")?
                    .as_arr(),
            )
        }
        fn key_origin(state: &Json, entry: &Json) -> Option<String> {
            let name = entry.as_arr()[0].get("ref")?.as_str()?;
            let origin = state.get("edges")?.get(name)?.get("props")?.get("origin")?;
            Some(origin.to_string())
        }
        fn values(entry: &Json) -> Vec<String> {
            entry.as_arr()[1]
                .get("set")
                .map(Json::as_arr)
                .unwrap_or(&[])
                .iter()
                .map(|v| v.get("fields").map(Json::to_string).unwrap_or_default())
                .collect()
        }
        let (Some(mine_map), Some(exp_map)) = (map_of(mine), map_of(expected)) else {
            return;
        };
        let Some(mut m) = a[root].props.get::<CrossHierarchyMapProp>() else {
            return;
        };
        if mine_map.len() != m.entries.len() || exp_map.len() != m.entries.len() {
            return;
        }
        let mut old: Vec<Option<(EdgeId, Vec<CrossHierarchyEdge>)>> =
            std::mem::take(&mut m.entries)
                .into_iter()
                .map(Some)
                .collect();
        let mine_keys: Vec<Option<String>> = mine_map.iter().map(|e| key_origin(mine, e)).collect();
        for exp_entry in exp_map {
            let origin = key_origin(expected, exp_entry);
            let Some(i) = (0..old.len()).find(|&i| old[i].is_some() && mine_keys[i] == origin)
            else {
                return;
            };
            let (key, vs) = old[i].take().expect("entry");
            let mine_values = values(&mine_map[i]);
            let mut taken: Vec<Option<CrossHierarchyEdge>> = vs.into_iter().map(Some).collect();
            let mut sorted = Vec::new();
            for ev in values(exp_entry) {
                let Some(j) =
                    (0..taken.len()).find(|&j| taken[j].is_some() && mine_values[j] == ev)
                else {
                    return;
                };
                sorted.push(taken[j].take().expect("value"));
            }
            sorted.extend(taken.into_iter().flatten());
            m.entries.push((key, sorted));
        }
        a[root].props.set::<CrossHierarchyMapProp>(Some(m));
    }
}
