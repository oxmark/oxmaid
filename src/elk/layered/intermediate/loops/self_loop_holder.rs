//! `SelfLoopHolder`: all self loop data of a node, installed as the node's
//! `SELF_LOOP_HOLDER` property.

use super::self_hyper_loop::SelfHyperLoop;
use super::self_hyper_loop_labels::SelfHyperLoopLabels;
use super::self_loop_edge::SelfLoopEdge;
use super::self_loop_port::SelfLoopPort;
use crate::elk::layered::graph::{Arena, NodeId, PortId};
use crate::elk::layered::options::{NodeType, PortSide};
use crate::elk::layered::props::{properties, DirectionProp, SpacingLabelLabel};
use crate::elk::layered::util::get_individual_or_inherited;

properties! {
    /// `InternalProperties.SELF_LOOP_HOLDER`.
    SelfLoopHolderProp: Option<SelfLoopHolder> = None, "selfLoopHolder";
}

/// `SelfLoopHolder`. It owns the ports (in the order of Java's
/// `LinkedHashMap<LPort, SelfLoopPort>`), the edges and the hyper loops.
#[derive(Clone, Debug)]
pub(crate) struct SelfLoopHolder {
    pub l_node: NodeId,
    pub sl_hyper_loops: Vec<SelfHyperLoop>,
    pub sl_ports: Vec<SelfLoopPort>,
    pub sl_edges: Vec<SelfLoopEdge>,
    pub are_ports_hidden: bool,
    pub routing_slot_count: [i32; 5],
}

const UNVISITED: i32 = 0;
const VISITED: i32 = 1;

impl SelfLoopHolder {
    /// `install(lNode)`: creates the holder and sets it on the node.
    pub fn install(a: &mut Arena, l_node: NodeId) {
        let mut h = SelfLoopHolder {
            l_node,
            sl_hyper_loops: Vec::new(),
            sl_ports: Vec::new(),
            sl_edges: Vec::new(),
            are_ports_hidden: false,
            routing_slot_count: [0; 5],
        };
        h.initialize(a);
        a[l_node].props.set::<SelfLoopHolderProp>(Some(h));
    }

    /// `needsSelfLoopProcessing(lNode)`.
    pub fn needs_self_loop_processing(a: &Arena, n: NodeId) -> bool {
        a[n].ty == NodeType::Normal && a.outgoing_edges(n).iter().any(|&e| a.is_self_loop(e))
    }

    fn initialize(&mut self, a: &mut Arena) {
        for e in a.outgoing_edges(self.l_node) {
            if a.is_self_loop(e) {
                let s = self.sl_port_for(a, a.source(e));
                let t = self.sl_port_for(a, a.target(e));
                let idx = self.sl_edges.len();
                self.sl_edges.push(SelfLoopEdge {
                    l_edge: e,
                    sl_hyper_loop: None,
                    sl_source: s,
                    sl_target: t,
                });
                self.sl_ports[s].outgoing_sl_edges.push(idx);
                self.sl_ports[t].incoming_sl_edges.push(idx);
            }
        }
        for p in &self.sl_ports {
            a[p.l_port].id = UNVISITED;
        }
        for i in 0..self.sl_ports.len() {
            if a[self.sl_ports[i].l_port].id == UNVISITED {
                self.initialize_hyper_loop(a, i);
            }
        }
    }

    fn sl_port_for(&mut self, a: &Arena, p: PortId) -> usize {
        match self.sl_ports.iter().position(|x| x.l_port == p) {
            Some(i) => i,
            None => {
                self.sl_ports.push(SelfLoopPort::new(a, p));
                self.sl_ports.len() - 1
            }
        }
    }

    /// The index of the self loop port of `p`, if any (`getSLPortMap().get`).
    pub fn sl_port_of(&self, p: PortId) -> Option<usize> {
        self.sl_ports.iter().position(|x| x.l_port == p)
    }

    fn initialize_hyper_loop(&mut self, a: &mut Arena, start: usize) {
        let loop_idx = self.sl_hyper_loops.len();
        self.sl_hyper_loops.push(SelfHyperLoop::default());
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(start);
        while let Some(cur) = queue.pop_front() {
            a[self.sl_ports[cur].l_port].id = VISITED;
            for e in self.sl_ports[cur].outgoing_sl_edges.clone() {
                self.add_self_loop_edge(a, loop_idx, e);
                let t = self.sl_edges[e].sl_target;
                if a[self.sl_ports[t].l_port].id == UNVISITED {
                    queue.push_back(t);
                }
            }
            for e in self.sl_ports[cur].incoming_sl_edges.clone() {
                self.add_self_loop_edge(a, loop_idx, e);
                let s = self.sl_edges[e].sl_source;
                if a[self.sl_ports[s].l_port].id == UNVISITED {
                    queue.push_back(s);
                }
            }
        }
    }

    /// `SelfHyperLoop.addSelfLoopEdge(slEdge)`.
    fn add_self_loop_edge(&mut self, a: &Arena, loop_idx: usize, e: usize) {
        if self.sl_hyper_loops[loop_idx].sl_edges.contains(&e) {
            return;
        }
        self.sl_hyper_loops[loop_idx].sl_edges.push(e);
        self.sl_edges[e].sl_hyper_loop = Some(loop_idx);
        let (s, t) = (self.sl_edges[e].sl_source, self.sl_edges[e].sl_target);
        let lp = &mut self.sl_hyper_loops[loop_idx];
        if !lp.sl_ports.contains(&s) {
            lp.sl_ports.push(s);
        }
        if !lp.sl_ports.contains(&t) {
            lp.sl_ports.push(t);
        }
        let labels = a[self.sl_edges[e].l_edge].labels.clone();
        if !labels.is_empty() {
            if self.sl_hyper_loops[loop_idx].sl_labels.is_none() {
                let n = self.l_node;
                let g = a.node_graph(n).expect("graph");
                let dir = a[g].props.get::<DirectionProp>();
                let spacing = get_individual_or_inherited::<SpacingLabelLabel>(a, n);
                self.sl_hyper_loops[loop_idx].sl_labels =
                    Some(SelfHyperLoopLabels::new(dir, spacing));
            }
            self.sl_hyper_loops[loop_idx]
                .sl_labels
                .as_mut()
                .unwrap()
                .add_l_labels(a, &labels);
        }
    }

    /// `SelfHyperLoop.computePortsPerSide()`.
    pub fn compute_ports_per_side(&mut self, a: &Arena, loop_idx: usize) {
        let mut by_side: Vec<(PortSide, Vec<usize>)> = Vec::new();
        for &p in &self.sl_hyper_loops[loop_idx].sl_ports {
            let side = a[self.sl_ports[p].l_port].side;
            match by_side.iter_mut().find(|(s, _)| *s == side) {
                Some((_, v)) => v.push(p),
                None => by_side.push((side, vec![p])),
            }
        }
        let lp = &mut self.sl_hyper_loops[loop_idx];
        lp.sl_ports_by_side = Some(by_side);
        lp.self_loop_type = super::self_loop_type::SelfLoopType::from_port_sides(lp.sides());
    }

    /// `SelfHyperLoop.setRoutingSlot(side, slot)`.
    pub fn set_routing_slot(&mut self, loop_idx: usize, side: PortSide, slot: i32) {
        self.sl_hyper_loops[loop_idx].routing_slot[side as usize] = slot;
        let c = &mut self.routing_slot_count[side as usize];
        *c = (*c).max(slot + 1);
    }

    /// The `LPort` of the self loop port `p`.
    pub fn l_port(&self, p: usize) -> PortId {
        self.sl_ports[p].l_port
    }
}

#[cfg(test)]
mod json {
    //! The holder as the Java oracle writes it: an object graph with
    //! `objid`s and `objref`s, fields in declaration order.

    use std::collections::HashMap;

    use super::super::self_hyper_loop_labels::LabelAlignment;
    use super::super::self_loop_type::SelfLoopType;
    use super::*;
    use crate::elk::json::Json;
    use crate::elk::layered::graph::{EdgeId, LabelId};
    use crate::elk::layered::options::{Direction, EnumSet, JavaEnum};
    use crate::elk::layered::state::{DumpCx, JsonValue, LoadCx};
    use crate::elk::math::KVector;

    const PKG: &str = "org.eclipse.elk.alg.layered.intermediate.loops.";

    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum Obj {
        Holder,
        Loop(usize),
        Port(usize),
        Edge(usize),
        Labels(usize),
    }

    struct Ser<'a> {
        h: &'a SelfLoopHolder,
        cx: &'a DumpCx,
        seen: HashMap<Obj, u32>,
    }

    fn list(v: Vec<Json>) -> Json {
        Json::Obj(vec![("list".into(), Json::Arr(v))])
    }

    fn ints(v: &[i32]) -> Json {
        list(v.iter().map(|&x| Json::Num(x as f64)).collect())
    }

    fn side_set(s: EnumSet<PortSide>) -> Json {
        Json::Obj(vec![(
            "set".into(),
            Json::Arr(s.iter().map(|x| Json::Str(x.name().into())).collect()),
        )])
    }

    fn opt<T>(v: Option<T>, f: impl FnOnce(T) -> Json) -> Json {
        v.map_or(Json::Null, f)
    }

    impl Ser<'_> {
        fn obj(&mut self, o: Obj) -> Json {
            if let Some(&id) = self.seen.get(&o) {
                return Json::Obj(vec![("objref".into(), Json::Num(id as f64))]);
            }
            let id = self.cx.next_objid();
            self.seen.insert(o, id);
            let h = self.h;
            let cx = self.cx;
            let (class, fields): (&str, Vec<(&str, Json)>) = match o {
                Obj::Holder => (
                    "SelfLoopHolder",
                    vec![
                        ("lNode", h.l_node.to_json(cx)),
                        (
                            "slHyperLoops",
                            list(
                                (0..h.sl_hyper_loops.len())
                                    .map(|i| self.obj(Obj::Loop(i)))
                                    .collect(),
                            ),
                        ),
                        (
                            "slPorts",
                            Json::Obj(vec![(
                                "map".into(),
                                Json::Arr(
                                    (0..h.sl_ports.len())
                                        .map(|i| {
                                            Json::Arr(vec![
                                                h.sl_ports[i].l_port.to_json(cx),
                                                self.obj(Obj::Port(i)),
                                            ])
                                        })
                                        .collect(),
                                ),
                            )]),
                        ),
                        ("arePortsHidden", Json::Bool(h.are_ports_hidden)),
                        ("routingSlotCount", ints(&h.routing_slot_count)),
                    ],
                ),
                Obj::Loop(i) => {
                    let l = &h.sl_hyper_loops[i];
                    let mut f = vec![("slHolder", self.obj(Obj::Holder))];
                    f.push((
                        "slPorts",
                        list(l.sl_ports.iter().map(|&p| self.obj(Obj::Port(p))).collect()),
                    ));
                    let edges = l.sl_edges.iter().map(|&e| self.obj(Obj::Edge(e))).collect();
                    f.push(("slEdges", Json::Obj(vec![("set".into(), Json::Arr(edges))])));
                    let labels = if l.sl_labels.is_some() {
                        self.obj(Obj::Labels(i))
                    } else {
                        Json::Null
                    };
                    f.push(("slLabels", labels));
                    f.push((
                        "selfLoopType",
                        opt(l.self_loop_type, |t| Json::Str(t.name().into())),
                    ));
                    let by_side = match &l.sl_ports_by_side {
                        None => Json::Null,
                        Some(m) => {
                            let mut entries = Vec::new();
                            for (side, ports) in m {
                                let ps = ports.iter().map(|&p| self.obj(Obj::Port(p))).collect();
                                entries
                                    .push(Json::Arr(vec![Json::Str(side.name().into()), list(ps)]));
                            }
                            Json::Obj(vec![("map".into(), Json::Arr(entries))])
                        }
                    };
                    f.push(("slPortsBySide", by_side));
                    let lm = l.leftmost_port.map(|p| self.obj(Obj::Port(p)));
                    f.push(("leftmostPort", lm.unwrap_or(Json::Null)));
                    let rm = l.rightmost_port.map(|p| self.obj(Obj::Port(p)));
                    f.push(("rightmostPort", rm.unwrap_or(Json::Null)));
                    f.push(("occupiedPortSides", side_set(l.occupied_port_sides)));
                    f.push(("routingSlot", ints(&l.routing_slot)));
                    ("SelfHyperLoop", f)
                }
                Obj::Port(i) => {
                    let p = &h.sl_ports[i];
                    let mut f = vec![
                        ("lPort", p.l_port.to_json(cx)),
                        ("hadOnlySelfLoops", Json::Bool(p.had_only_self_loops)),
                    ];
                    let inc = p
                        .incoming_sl_edges
                        .iter()
                        .map(|&e| self.obj(Obj::Edge(e)))
                        .collect();
                    f.push(("incomingSLEdges", list(inc)));
                    let out = p
                        .outgoing_sl_edges
                        .iter()
                        .map(|&e| self.obj(Obj::Edge(e)))
                        .collect();
                    f.push(("outgoingSLEdges", list(out)));
                    f.push(("isHidden", Json::Bool(p.is_hidden)));
                    ("SelfLoopPort", f)
                }
                Obj::Edge(i) => {
                    let e = &h.sl_edges[i];
                    let mut f = vec![("lEdge", e.l_edge.to_json(cx))];
                    let lp = e.sl_hyper_loop.map(|l| self.obj(Obj::Loop(l)));
                    f.push(("slHyperLoop", lp.unwrap_or(Json::Null)));
                    f.push(("slSource", self.obj(Obj::Port(e.sl_source))));
                    f.push(("slTarget", self.obj(Obj::Port(e.sl_target))));
                    ("SelfLoopEdge", f)
                }
                Obj::Labels(i) => {
                    let l = h.sl_hyper_loops[i].sl_labels.as_ref().unwrap();
                    let mut f = vec![
                        ("id", Json::Num(l.id as f64)),
                        (
                            "lLabels",
                            list(l.l_labels.iter().map(|x| x.to_json(cx)).collect()),
                        ),
                        ("size", l.size.to_json(cx)),
                        ("position", l.position.to_json(cx)),
                        (
                            "layoutDirection",
                            Json::Str(l.layout_direction.name().into()),
                        ),
                        ("labelLabelSpacing", Json::Num(l.label_label_spacing)),
                        ("side", opt(l.side, |s| Json::Str(s.name().into()))),
                        (
                            "alignment",
                            opt(l.alignment, |s| Json::Str(s.name().into())),
                        ),
                    ];
                    let r = l
                        .alignment_reference_sl_port
                        .map(|p| self.obj(Obj::Port(p)));
                    f.push(("alignmentReferenceSLPort", r.unwrap_or(Json::Null)));
                    ("SelfHyperLoopLabels", f)
                }
            };
            Json::Obj(vec![
                ("obj".into(), Json::Str(format!("{PKG}{class}"))),
                ("objid".into(), Json::Num(id as f64)),
                (
                    "fields".into(),
                    Json::Obj(fields.into_iter().map(|(k, v)| (k.into(), v)).collect()),
                ),
            ])
        }
    }

    /// Reads the object graph: `objid` to its JSON object.
    fn collect<'a>(j: &'a Json, out: &mut HashMap<i64, &'a Json>) {
        match j {
            Json::Obj(m) => {
                if let Some(id) = j.get("objid").and_then(Json::as_f64) {
                    out.insert(id as i64, j);
                }
                for (_, v) in m {
                    collect(v, out);
                }
            }
            Json::Arr(a) => a.iter().for_each(|v| collect(v, out)),
            _ => {}
        }
    }

    fn id_of(j: &Json) -> Result<i64, String> {
        j.get("objid")
            .or_else(|| j.get("objref"))
            .and_then(Json::as_f64)
            .map(|x| x as i64)
            .ok_or_else(|| format!("expected an object, got {j}"))
    }

    fn items(j: &Json, key: &str) -> Vec<Json> {
        j.get(key).map(|x| x.as_arr().to_vec()).unwrap_or_default()
    }

    struct De<'a> {
        objs: HashMap<i64, &'a Json>,
        ports: HashMap<i64, usize>,
        loops: HashMap<i64, usize>,
        edges: Vec<i64>,
    }

    impl De<'_> {
        fn edge(&mut self, j: &Json) -> Result<usize, String> {
            let id = id_of(j)?;
            Ok(match self.edges.iter().position(|&x| x == id) {
                Some(i) => i,
                None => {
                    self.edges.push(id);
                    self.edges.len() - 1
                }
            })
        }
        fn port(&self, j: &Json) -> Result<usize, String> {
            self.ports
                .get(&id_of(j)?)
                .copied()
                .ok_or_else(|| "unknown self loop port".to_string())
        }
        fn opt_port(&self, j: Option<&Json>) -> Result<Option<usize>, String> {
            match j {
                None | Some(Json::Null) => Ok(None),
                Some(j) => self.port(j).map(Some),
            }
        }
        fn fields(&self, j: &Json) -> Result<&Json, String> {
            let id = id_of(j)?;
            self.objs
                .get(&id)
                .and_then(|o| o.get("fields"))
                .ok_or_else(|| format!("object {id} without fields"))
        }
    }

    fn enum_of<T: JavaEnum>(j: Option<&Json>) -> Option<T> {
        j.and_then(Json::as_str).and_then(T::from_name)
    }

    fn int_list(j: Option<&Json>) -> [i32; 5] {
        let mut r = [0; 5];
        if let Some(j) = j {
            for (i, v) in items(j, "list").iter().enumerate().take(5) {
                r[i] = v.as_f64().unwrap_or(0.0) as i32;
            }
        }
        r
    }

    impl JsonValue for SelfLoopHolder {
        fn from_json(j: &Json, cx: &LoadCx) -> Result<Self, String> {
            let mut objs = HashMap::new();
            collect(j, &mut objs);
            let mut de = De {
                objs,
                ports: HashMap::new(),
                loops: HashMap::new(),
                edges: Vec::new(),
            };
            let f = j.get("fields").ok_or("holder without fields")?;
            let port_entries = items(f.get("slPorts").ok_or("slPorts")?, "map");
            for (i, kv) in port_entries.iter().enumerate() {
                de.ports.insert(id_of(&kv.as_arr()[1])?, i);
            }
            let loop_items = items(f.get("slHyperLoops").ok_or("slHyperLoops")?, "list");
            for (i, l) in loop_items.iter().enumerate() {
                de.loops.insert(id_of(l)?, i);
            }
            let mut ports = Vec::new();
            for kv in &port_entries {
                let pf = de.fields(&kv.as_arr()[1])?.clone();
                let mut inc = Vec::new();
                for e in items(pf.get("incomingSLEdges").ok_or("incoming")?, "list") {
                    inc.push(de.edge(&e)?);
                }
                let mut out = Vec::new();
                for e in items(pf.get("outgoingSLEdges").ok_or("outgoing")?, "list") {
                    out.push(de.edge(&e)?);
                }
                ports.push(SelfLoopPort {
                    l_port: PortId::from_json(pf.get("lPort").ok_or("lPort")?, cx)?,
                    had_only_self_loops: pf
                        .get("hadOnlySelfLoops")
                        .and_then(Json::as_bool)
                        .unwrap_or(false),
                    incoming_sl_edges: inc,
                    outgoing_sl_edges: out,
                    is_hidden: pf.get("isHidden").and_then(Json::as_bool).unwrap_or(false),
                });
            }
            let mut loops = Vec::new();
            for l in &loop_items {
                let lf = de.fields(l)?.clone();
                let mut lp = SelfHyperLoop::default();
                for p in items(lf.get("slPorts").ok_or("slPorts")?, "list") {
                    lp.sl_ports.push(de.port(&p)?);
                }
                for e in items(lf.get("slEdges").ok_or("slEdges")?, "set") {
                    lp.sl_edges.push(de.edge(&e)?);
                }
                if let Some(lj) = lf.get("slLabels").filter(|x| !matches!(x, Json::Null)) {
                    let bf = de.fields(lj)?.clone();
                    let mut labels = SelfHyperLoopLabels::new(
                        enum_of::<Direction>(bf.get("layoutDirection"))
                            .unwrap_or(Direction::Undefined),
                        bf.get("labelLabelSpacing")
                            .and_then(Json::as_f64)
                            .unwrap_or(0.0),
                    );
                    labels.id = bf.get("id").and_then(Json::as_f64).unwrap_or(0.0) as i32;
                    for x in items(bf.get("lLabels").ok_or("lLabels")?, "list") {
                        labels.l_labels.push(LabelId::from_json(&x, cx)?);
                    }
                    labels.size = KVector::from_json(bf.get("size").ok_or("size")?, cx)?;
                    labels.position =
                        KVector::from_json(bf.get("position").ok_or("position")?, cx)?;
                    labels.side = enum_of::<PortSide>(bf.get("side"));
                    labels.alignment = enum_of::<LabelAlignment>(bf.get("alignment"));
                    labels.alignment_reference_sl_port =
                        de.opt_port(bf.get("alignmentReferenceSLPort"))?;
                    lp.sl_labels = Some(labels);
                }
                lp.self_loop_type = enum_of::<SelfLoopType>(lf.get("selfLoopType"));
                if let Some(m) = lf.get("slPortsBySide").filter(|x| !matches!(x, Json::Null)) {
                    let mut v = Vec::new();
                    for kv in items(m, "map") {
                        let a = kv.as_arr();
                        let side = enum_of::<PortSide>(Some(&a[0])).ok_or("port side")?;
                        let mut ps = Vec::new();
                        for p in items(&a[1], "list") {
                            ps.push(de.port(&p)?);
                        }
                        v.push((side, ps));
                    }
                    lp.sl_ports_by_side = Some(v);
                }
                lp.leftmost_port = de.opt_port(lf.get("leftmostPort"))?;
                lp.rightmost_port = de.opt_port(lf.get("rightmostPort"))?;
                for s in items(lf.get("occupiedPortSides").ok_or("occupied")?, "set") {
                    lp.occupied_port_sides
                        .insert(enum_of::<PortSide>(Some(&s)).ok_or("port side")?);
                }
                lp.routing_slot = int_list(lf.get("routingSlot"));
                loops.push(lp);
            }
            let mut edges = Vec::new();
            for k in 0..de.edges.len() {
                let id = de.edges[k];
                let ef = de
                    .objs
                    .get(&id)
                    .and_then(|o| o.get("fields"))
                    .ok_or("edge without fields")?;
                let hl = match ef.get("slHyperLoop") {
                    None | Some(Json::Null) => None,
                    Some(x) => Some(*de.loops.get(&id_of(x)?).ok_or("unknown loop")?),
                };
                edges.push(SelfLoopEdge {
                    l_edge: EdgeId::from_json(ef.get("lEdge").ok_or("lEdge")?, cx)?,
                    sl_hyper_loop: hl,
                    sl_source: de.port(ef.get("slSource").ok_or("slSource")?)?,
                    sl_target: de.port(ef.get("slTarget").ok_or("slTarget")?)?,
                });
            }
            Ok(SelfLoopHolder {
                l_node: NodeId::from_json(f.get("lNode").ok_or("lNode")?, cx)?,
                sl_hyper_loops: loops,
                sl_ports: ports,
                sl_edges: edges,
                are_ports_hidden: f
                    .get("arePortsHidden")
                    .and_then(Json::as_bool)
                    .unwrap_or(false),
                routing_slot_count: int_list(f.get("routingSlotCount")),
            })
        }

        fn to_json(&self, cx: &DumpCx) -> Json {
            Ser {
                h: self,
                cx,
                seen: HashMap::new(),
            }
            .obj(Obj::Holder)
        }
    }
}
