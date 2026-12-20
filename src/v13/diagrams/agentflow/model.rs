//! `diagram-agentflow/src/parser/model.ts`, `shapes.ts` and `containment.ts`: the agentflow
//! model and its builder (v12's `AgentFlowDB` on the flow family's builder base): flows,
//! connectors, `global` blocks, vertex kinds from shapes, and v12's `getData` containment rules
//! (collapsed flows, the parent cut where a nesting would close a cycle). Warnings are dropped.

use std::collections::{HashMap, HashSet};

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::svg::style::js_trim;
use crate::v13::shared::layout::pin::{read_pin, PinValues};
use crate::v13::shared::parser::flow::kinds::is_valid_shape;
use crate::v13::shared::parser::flow::model::{
    count_char, js_string_of, shape_data_label, unquote_label, BuildError, BuildResult,
    BuilderBase, BuilderLimits, ClassRecord, DocItem, EdgeRecord, FlowBuilder, LabelText,
    LabelType, LinkInfo, VertexParts, VertexRecord,
};

/// The id v12 reserves for its connectors pseudo-flow.
pub(crate) const RESERVED_ID: &str = "connectors";

/// The shapes agentflow draws a vertex with (`AgentflowShape`), and v12's collapsed card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum AfShape {
    #[default]
    Rounded,
    FrRect,
    LeanR,
    Diam,
    LinDoc,
    Hex,
    CollapsedGroup,
}

impl AfShape {
    /// The shape's name in the layout graph.
    pub(crate) fn name(self) -> &'static str {
        match self {
            AfShape::Rounded => "rounded",
            AfShape::FrRect => "fr-rect",
            AfShape::LeanR => "lean-r",
            AfShape::Diam => "diam",
            AfShape::LinDoc => "lin-doc",
            AfShape::Hex => "hex",
            AfShape::CollapsedGroup => "collapsedGroup",
        }
    }
}

/// `VertexKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum VertexKind {
    #[default]
    Task,
    Tool,
    Input,
    Decision,
    Refdoc,
    Action,
    Connector,
}

impl VertexKind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            VertexKind::Task => "task",
            VertexKind::Tool => "tool",
            VertexKind::Input => "input",
            VertexKind::Decision => "decision",
            VertexKind::Refdoc => "refdoc",
            VertexKind::Action => "action",
            VertexKind::Connector => "connector",
        }
    }

    /// `KIND_SLOT`.
    pub(crate) fn slot(self) -> usize {
        match self {
            VertexKind::Tool => 0,
            VertexKind::Task => 1,
            VertexKind::Decision => 2,
            VertexKind::Input => 3,
            VertexKind::Refdoc => 4,
            VertexKind::Connector => 5,
            VertexKind::Action => 6,
        }
    }
}

/// `SHAPE_ALIASES`.
fn alias(shape: &str) -> Option<&'static str> {
    Some(match shape {
        "task" => "roundedRect",
        "tool" => "subroutine",
        "input" | "lean_right" => "lean-right",
        "decision" => "diamond",
        "refdoc" => "lin-doc",
        "action" => "hexagon",
        "round" => "rect",
        _ => return None,
    })
}

/// `resolveShape`.
fn resolve_shape(shape: &str) -> &str {
    alias(shape).unwrap_or(shape)
}

/// `REMOVED_SHAPES`.
const REMOVED: [&str; 27] = [
    "doc",
    "stadium",
    "terminal",
    "circle",
    "trapezoid",
    "inv_trapezoid",
    "inv-trapezoid",
    "doublecircle",
    "double-circle",
    "typeDeclaration",
    "procs",
    "lean_left",
    "lean-left",
    "in-out",
    "cylinder",
    "ellipse",
    "odd",
    "tag-rect",
    "tagged-rectangle",
    "delay",
    "half-rounded-rectangle",
    "lin-rect",
    "lined-rectangle",
    "win-pane",
    "window-pane",
    "curv-trap",
    "curved-trapezoid",
];

/// `ALLOWED`.
fn allowed(name: &str) -> Option<AfShape> {
    Some(match name {
        "roundedRect" => AfShape::Rounded,
        "subroutine" | "subprocess" | "subproc" | "framed-rectangle" => AfShape::FrRect,
        "lean-right" => AfShape::LeanR,
        "diamond" => AfShape::Diam,
        "lin-doc" | "lined-document" => AfShape::LinDoc,
        "hexagon" | "hex" => AfShape::Hex,
        _ => return None,
    })
}

fn kind_of_shape(s: AfShape) -> VertexKind {
    match s {
        AfShape::FrRect => VertexKind::Tool,
        AfShape::LeanR => VertexKind::Input,
        AfShape::Diam => VertexKind::Decision,
        AfShape::LinDoc => VertexKind::Refdoc,
        AfShape::Hex => VertexKind::Action,
        _ => VertexKind::Task,
    }
}

/// `vertexKind`.
fn vertex_kind(ty: Option<&str>) -> VertexKind {
    kind_of_shape(
        ty.and_then(|t| allowed(resolve_shape(t)))
            .unwrap_or(AfShape::Rounded),
    )
}

/// `drawnShape`: the shape a vertex of `ty` is drawn with.
fn drawn_shape(ty: Option<&str>) -> AfShape {
    let resolved = ty.map(resolve_shape);
    let name = match resolved {
        None | Some("square") => "squareRect",
        Some(n) => n,
    };
    if name == "squareRect" || name == "rect" || REMOVED.contains(&name) {
        return AfShape::Rounded;
    }
    allowed(name).unwrap_or(AfShape::Rounded)
}

/// `AgentflowVertex`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct AfVertex {
    pub id: String,
    pub ast: String,
    pub text: String,
    pub label_type: LabelType,
    pub ty: Option<String>,
    pub kind: VertexKind,
    pub shape: AfShape,
    pub connector: bool,
    pub styles: Vec<String>,
    pub classes: Vec<String>,
    pub metadata: Option<Map>,
    pub pin: Option<PinValues>,
    pub parent: Option<String>,
    pub collapsed_into: Option<String>,
    pub link: Option<String>,
    pub link_target: Option<String>,
}

impl VertexRecord for AfVertex {
    fn ast(&self) -> &str {
        &self.ast
    }
    fn set_ast(&mut self, ast: String) {
        self.ast = ast;
    }
    fn classes_mut(&mut self) -> &mut Vec<String> {
        &mut self.classes
    }
    fn set_link(&mut self, url: &str, target: Option<&str>) {
        self.link = Some(url.to_string());
        self.link_target = target.map(str::to_string);
    }
}

pub(crate) type AfEdge = EdgeRecord<()>;

/// `AgentflowFlowModel`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct AfFlow {
    pub id: String,
    pub ast: String,
    pub title: String,
    pub label_type: LabelType,
    pub nodes: Vec<String>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
    pub dir: Option<String>,
    pub metadata: Option<Map>,
    pub collapsed: bool,
    pub parent: Option<String>,
    pub collapsed_into: Option<String>,
}

/// `AgentflowModel`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct AgentflowModel {
    pub direction: String,
    pub vertices: Vec<AfVertex>,
    pub edges: Vec<AfEdge>,
    /// In v12's order: each when its `end` closes it.
    pub flows: Vec<AfFlow>,
    pub default_interpolate: Option<String>,
    pub default_style: Option<Vec<String>>,
    pub classes: Vec<ClassRecord>,
    pub tooltips: Vec<(String, String)>,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}

/// `{ ...a, ...b }` of two YAML maps.
fn merged(a: Option<&Map>, b: &Map) -> Map {
    let mut out = a.cloned().unwrap_or_default();
    for (k, v) in b.iter() {
        out.insert(k, v.clone());
    }
    out
}

/// v12 agentflow's `destructLink`: `--+[x>]` and `-.+-`, or `-- text --+[x>]`.
pub(crate) fn destruct_link(end: &str, start: Option<&str>) -> LinkInfo {
    let s = js_trim(end);
    let last = s.chars().last();
    let mut line = s.get(..s.len().saturating_sub(1)).unwrap_or("");
    let ty = match last {
        Some('x') => "arrow_cross",
        Some('>') => "arrow_point",
        _ => {
            line = s;
            "arrow_open"
        }
    };
    let mut stroke = "normal";
    let mut length = line.chars().count().saturating_sub(1);
    let dots = count_char('.', line);
    if dots > 0 {
        stroke = "dotted";
        length = dots;
    }
    if let Some(start) = start {
        if js_trim(start).contains('.') != (stroke == "dotted") {
            return LinkInfo {
                ty: "INVALID".into(),
                stroke: "INVALID".into(),
                ..Default::default()
            };
        }
    }
    LinkInfo {
        ty: ty.into(),
        stroke: stroke.into(),
        length: Some(length),
        text: None,
        id: None,
    }
}

/// `AgentflowBuilder`: one parse's model, in v12 AgentFlowDB order.
pub(crate) struct Builder {
    base: BuilderBase<AfVertex, ()>,
    flows: Vec<AfFlow>,
    flow_by_id: HashMap<String, usize>,
    global_nodes: HashSet<String>,
    members: HashSet<String>,
    sub_count: usize,
}

impl FlowBuilder for Builder {
    type Vertex = AfVertex;
    type EdgeExt = ();

    fn base(&mut self) -> &mut BuilderBase<AfVertex, ()> {
        &mut self.base
    }

    fn base_ref(&self) -> &BuilderBase<AfVertex, ()> {
        &self.base
    }

    fn container_classes(&mut self, id: &str) -> Option<&mut Vec<String>> {
        let k = *self.flow_by_id.get(id)?;
        Some(&mut self.flows[k].classes)
    }

    fn add_vertex(&mut self, id: &str, ast: &str, parts: VertexParts) -> BuildResult {
        if js_trim(id).is_empty() {
            return Ok(());
        }
        // v12 resolved the alias in the metadata itself before routing it anywhere.
        let mut authored: Option<Value> = None;
        let doc = match parts.data {
            Some(Some(m)) => {
                let mut d = m;
                authored = d.get("shape").cloned();
                if let Some(Value::Str(s)) = &authored {
                    let r = resolve_shape(s);
                    if r != s {
                        d.insert("shape", Value::Str(r.to_string()));
                    }
                }
                Some(d)
            }
            _ => None,
        };
        if self.routed(id, doc.as_ref()) {
            return Ok(());
        }
        if !self.base.vertices.has(id) {
            self.base.check_node_limit()?;
            self.base.vertices.insert(
                id,
                AfVertex {
                    id: id.to_string(),
                    ast: ast.to_string(),
                    text: id.to_string(),
                    ..Default::default()
                },
            );
        }
        let vertex = self
            .base
            .vertices
            .get_mut(id)
            .expect("vertex was just made");
        if let Some(label) = &parts.label {
            vertex.label_type = label.ty;
            vertex.text = unquote_label(js_trim(&label.text)).to_string();
        }
        if let Some(ty) = parts.ty {
            vertex.ty = Some(ty);
        }
        if let Some(styles) = parts.styles {
            vertex.styles.extend(styles);
        }
        let Some(doc) = doc else { return Ok(()) };
        vertex.metadata = Some(merged(vertex.metadata.as_ref(), &doc));
        if let Some(shape) = doc.get("shape").filter(|v| v.truthy()) {
            data_shape(vertex, authored.as_ref(), shape)?;
        }
        if doc.get("label").is_some_and(Value::truthy) {
            let text = js_string_of(doc.get("label").unwrap_or(&Value::Null));
            let (text, ty) = shape_data_label(&text, doc.get("labelType"));
            vertex.text = text;
            vertex.label_type = ty;
        }
        if let Ok(Some(values)) = read_pin(Some(&Value::Obj(doc))) {
            vertex.pin = Some(values);
        }
        Ok(())
    }
}

/// v12's `@{ shape }` checks, which threw: unknown shapes are errors.
fn data_shape(vertex: &mut AfVertex, authored: Option<&Value>, shape: &Value) -> BuildResult {
    let Some(Value::Str(a)) = authored else {
        return Err(BuildError::new(format!(
            "No such shape: {}.",
            authored.map(js_string_of).unwrap_or_default()
        )));
    };
    if *a != a.to_lowercase() || a.contains('_') {
        return Err(BuildError::new(format!(
            "No such shape: {a}. Shape names should be lowercase."
        )));
    }
    let resolved = js_string_of(shape);
    if !is_valid_shape(&resolved) {
        return Err(BuildError::new(format!("No such shape: {resolved}.")));
    }
    vertex.ty = Some(resolved);
    Ok(())
}

/// The end of `id`'s chain of links, with path compression.
fn root_of(links: &mut HashMap<String, String>, id: &str) -> String {
    let mut r = id.to_string();
    while let Some(next) = links.get(&r) {
        r = next.clone();
    }
    let mut x = id.to_string();
    while x != r {
        let Some(next) = links.insert(x, r.clone()) else {
            break;
        };
        x = next;
    }
    r
}

impl Builder {
    pub(crate) fn new(limits: BuilderLimits) -> Self {
        Builder {
            base: BuilderBase::new(limits),
            flows: Vec::new(),
            flow_by_id: HashMap::new(),
            global_nodes: HashSet::new(),
            members: HashSet::new(),
            sub_count: 0,
        }
    }

    /// v12's routing of a mention: metadata of a flow or a connector goes to it, the reserved
    /// `connectors` id and an edge id make no vertex.
    fn routed(&mut self, id: &str, doc: Option<&Map>) -> bool {
        if let (Some(&k), Some(doc)) = (self.flow_by_id.get(id), doc) {
            let flow = &mut self.flows[k];
            let m = merged(flow.metadata.as_ref(), doc);
            flow.collapsed = m.get("view").and_then(Value::as_str) == Some("collapsed");
            flow.metadata = Some(m);
            return true;
        }
        if let Some(v) = self.base.vertices.get_mut(id) {
            if v.connector {
                if let Some(doc) = doc {
                    v.metadata = Some(merged(v.metadata.as_ref(), doc));
                    return true;
                }
            }
        }
        if id == RESERVED_ID {
            return true;
        }
        let Some(e) = self.base.edge_named(id) else {
            return false;
        };
        if let Some(doc) = doc {
            self.base.edge_data(e, doc);
        }
        true
    }

    /// `addVertex` with a `@{ … }` block alone.
    pub(crate) fn add_vertex_data(&mut self, id: &str, ast: &str, data: Map) -> BuildResult {
        self.add_vertex(
            id,
            ast,
            VertexParts {
                data: Some(Some(data)),
                ..Default::default()
            },
        )
    }

    /// v12 `addSubGraph` for `flow`: returns the flow id and this opening's AST id.
    pub(crate) fn add_flow(
        &mut self,
        id_text: Option<&LabelText>,
        list: &[DocItem],
        title_text: Option<&LabelText>,
        ast_for: impl FnOnce(&str) -> String,
    ) -> (String, String) {
        let (node_list, dir) = self.base.listed(list);
        let id = match id_text {
            Some(t) => js_trim(&t.text).to_string(),
            None => format!("subGraph{}", self.sub_count),
        };
        self.sub_count += 1;
        let nodes: Vec<String> = node_list
            .into_iter()
            .filter(|n| *n != id && !self.global_nodes.contains(n) && !self.members.contains(n))
            .collect();
        for n in &nodes {
            self.members.insert(n.clone());
        }
        let ast = ast_for(&id);
        let title = js_trim(title_text.map_or("", |t| t.text.as_str())).to_string();
        if let Some(&k) = self.flow_by_id.get(&id) {
            let f = &mut self.flows[k];
            f.nodes.extend(nodes);
            if !title.is_empty() {
                f.title = title;
            }
            if dir.is_some() {
                f.dir = dir;
            }
            return (id, ast);
        }
        self.flow_by_id.insert(id.clone(), self.flows.len());
        self.flows.push(AfFlow {
            id: id.clone(),
            ast: ast.clone(),
            title,
            label_type: title_text.map_or(LabelType::Markdown, |t| t.ty),
            nodes,
            dir,
            ..Default::default()
        });
        (id, ast)
    }

    /// v12 `addGlobal`.
    pub(crate) fn add_global(&mut self, list: &[DocItem]) {
        let mut add = |s: &str| {
            let id = js_trim(s);
            if !id.is_empty() {
                self.global_nodes.insert(id.to_string());
            }
        };
        for item in list {
            match item {
                DocItem::Str(s) => add(s),
                DocItem::List(l) => l.iter().for_each(|s| add(s)),
                DocItem::Dir(_) => {}
            }
        }
    }

    /// v12 `addConnector`: returns the id.
    pub(crate) fn add_connector(
        &mut self,
        name: &str,
        title: Option<&LabelText>,
        ast: &str,
    ) -> String {
        let id = js_trim(name).to_string();
        if id.is_empty() {
            return id;
        }
        let t = js_trim(title.map_or("", |t| t.text.as_str())).to_string();
        let label_type = match title {
            Some(tt) if !t.is_empty() => tt.ty,
            _ => LabelType::Text,
        };
        if let Some(existing) = self.base.vertices.get_mut(&id) {
            if existing.connector {
                if !t.is_empty() {
                    existing.text = t;
                    existing.label_type = label_type;
                }
                return id;
            }
        }
        let connector = AfVertex {
            id: id.clone(),
            ast: ast.to_string(),
            text: if t.is_empty() { id.clone() } else { t },
            label_type,
            kind: VertexKind::Connector,
            connector: true,
            ..Default::default()
        };
        match self.base.vertices.get_mut(&id) {
            // A connector keeps the replaced vertex's place.
            Some(v) => *v = connector,
            None => {
                self.base.vertices.insert(&id, connector);
            }
        }
        id
    }

    /// `collapsedInto`: the outermost collapsed flow of every id hidden in one.
    fn collapsed_into(&self) -> HashMap<String, String> {
        let mut hidden: HashMap<String, String> = HashMap::new();
        let mut roots: HashSet<&str> = HashSet::new();
        let mut redirect: HashMap<String, String> = HashMap::new();
        for flow in &self.flows {
            if !flow.collapsed || hidden.contains_key(&flow.id) {
                continue;
            }
            let root = flow.id.as_str();
            roots.insert(root);
            let mut seen: HashSet<&str> = HashSet::new();
            let mut stack: Vec<&str> = vec![root];
            while let Some(at) = stack.pop() {
                if !seen.insert(at) {
                    continue;
                }
                if at != root && roots.contains(at) {
                    redirect.insert(at.to_string(), root.to_string());
                    continue;
                }
                let Some(&k) = self.flow_by_id.get(at) else {
                    continue;
                };
                for child in self.flows[k].nodes.iter().rev() {
                    if child == root || seen.contains(child.as_str()) {
                        continue;
                    }
                    hidden.insert(child.clone(), root.to_string());
                    stack.push(child);
                }
            }
        }
        let mut out = HashMap::with_capacity(hidden.len());
        for (id, h) in hidden {
            let r = root_of(&mut redirect, &h);
            out.insert(id, r);
        }
        out
    }

    /// `finish` and `model`: v12's `getData` rules, then the model.
    pub(crate) fn finish(mut self, title: Option<String>) -> AgentflowModel {
        if !self.global_nodes.is_empty() {
            let g = &self.global_nodes;
            for flow in &mut self.flows {
                if flow.nodes.iter().any(|n| g.contains(n)) {
                    flow.nodes.retain(|n| !g.contains(n));
                }
            }
        }
        for v in &mut self.base.vertices.list {
            if !v.connector {
                v.kind = vertex_kind(v.ty.as_deref());
            }
        }
        let into = self.collapsed_into();
        // `containment`: the flows last first, hidden ones left out.
        let mut parent: HashMap<String, String> = HashMap::new();
        let mut up: HashMap<String, String> = HashMap::new();
        for flow in self.flows.iter().rev() {
            if into.contains_key(&flow.id) {
                continue;
            }
            for id in &flow.nodes {
                let top = root_of(&mut up, &flow.id);
                if top == *id {
                    continue;
                }
                parent.insert(id.clone(), flow.id.clone());
                up.insert(id.clone(), top);
            }
        }
        for flow in &mut self.flows {
            flow.parent = parent.get(&flow.id).cloned();
            flow.collapsed_into = into.get(&flow.id).cloned();
        }
        for v in &mut self.base.vertices.list {
            v.parent = parent.get(&v.id).cloned();
            v.collapsed_into = into.get(&v.id).cloned();
            v.shape = drawn_shape(v.ty.as_deref());
        }
        let base = self.base;
        let mut flows = self.flows;
        let mut vertices = Vec::with_capacity(base.vertices.list.len());
        for v in base.vertices.list {
            match self.flow_by_id.get(&v.id) {
                // A vertex with a flow's id is that flow's group node in v12.
                Some(&k) => {
                    flows[k].styles = v.styles;
                    flows[k].classes = v.classes;
                }
                None => vertices.push(v),
            }
        }
        AgentflowModel {
            direction: base.direction,
            vertices,
            edges: base.edges,
            flows,
            default_interpolate: base.default_interpolate,
            default_style: base.default_style,
            classes: base.classes,
            tooltips: base.tooltips,
            title,
            acc_title: base.acc_title,
            acc_descr: base.acc_descr,
        }
    }
}
