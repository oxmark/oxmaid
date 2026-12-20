//! `shared/src/parser/flow-model.ts`: the flow family's model builder base, what v12's `FlowDB`
//! did with the statements every dialect has (links, `linkStyle`, `classDef`, `class`, `click`,
//! the direction and the accessibility fields), in v12's order. A dialect's builder holds a
//! [`BuilderBase`] and adds its vertices and containers ([`FlowBuilder`]).
//!
//! Text is kept as written (sanitising happens when SVG is written), links keep the URL as
//! written (checked at render time), callbacks are recorded instead of bound, and errors are
//! returned ([`BuildError`]): every error diagnostic fails the render.

use std::collections::HashMap;

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::svg::style::js_trim;

/// How a label is written: plain, in quotes, or in backticks inside quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LabelType {
    #[default]
    Text,
    String,
    Markdown,
}

/// A label's text as v12 read it, and how it is written (`FlowLabelText`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct LabelText {
    pub text: String,
    pub ty: LabelType,
}

/// `flowLabelType`: anything but `text` and `string` is markdown.
pub(crate) fn flow_label_type(v: Option<&Value>) -> LabelType {
    match v.and_then(Value::as_str) {
        Some("text") => LabelType::Text,
        Some("string") => LabelType::String,
        _ => LabelType::Markdown,
    }
}

/// `shapeDataLabel`: a `@{ label }` value; a markdown string (in backticks once YAML read it)
/// is markdown without them.
pub(crate) fn shape_data_label(text: &str, ty: Option<&Value>) -> (String, LabelType) {
    if ty.is_none() {
        let t = js_trim(text);
        if let Some(inner) = t
            .strip_prefix('`')
            .and_then(|r| r.strip_suffix('`'))
            .filter(|inner| !inner.contains('`'))
        {
            return (inner.to_string(), LabelType::Markdown);
        }
        return (text.to_string(), LabelType::Text);
    }
    (text.to_string(), flow_label_type(ty))
}

/// `unquoteLabel`: `text` without the quotes around it, if it has both.
pub(crate) fn unquote_label(text: &str) -> &str {
    // A lone `"` stays: `substring(1, 0)` swaps its arguments.
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        &text[1..text.len() - 1]
    } else {
        text
    }
}

/// `countChar`.
pub(crate) fn count_char(ch: char, s: &str) -> usize {
    s.chars().filter(|&c| c == ch).count()
}

/// JavaScript's `String(value)` of a YAML value.
pub(crate) fn js_string_of(v: &Value) -> String {
    match v {
        Value::Arr(a) => a
            .iter()
            .map(|x| match x {
                Value::Null => String::new(),
                x => js_string_of(x),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Obj(_) => "[object Object]".into(),
        v => v.js_string().unwrap_or_default(),
    }
}

/// What a link's arrow says, as v12's `destructLink` read it (`FlowLinkInfo`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct LinkInfo {
    pub ty: String,
    pub stroke: String,
    pub length: Option<usize>,
    pub text: Option<LabelText>,
    pub id: Option<String>,
}

/// An item of a block body as v12's grammar collects it (`FlowDocItem`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DocItem {
    Str(String),
    List(Vec<String>),
    Dir(String),
}

/// What one mention of a vertex sets (`FlowVertexParts`).
#[derive(Debug, Clone, Default)]
pub(crate) struct VertexParts {
    pub label: Option<LabelText>,
    pub ty: Option<String>,
    pub styles: Option<Vec<String>>,
    pub props: Option<(String, String)>,
    /// The `@{ … }` block: `Some(None)` when it is no map.
    pub data: Option<Option<Map>>,
}

/// An edge record (`FlowEdgeRecord`), with the dialect's own fields in `ext`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct EdgeRecord<X> {
    /// The user's `id@` or `L_<start>_<end>_<n>`.
    pub id: String,
    pub ast: String,
    pub is_user_defined_id: bool,
    pub start: String,
    pub end: String,
    pub ty: String,
    pub stroke: String,
    pub length: Option<usize>,
    pub text: String,
    pub label_type: LabelType,
    pub classes: Vec<String>,
    pub style: Option<Vec<String>>,
    pub interpolate: Option<String>,
    pub animate: Option<bool>,
    pub animation: Option<String>,
    pub ext: X,
}

/// `FlowClassRecord`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ClassRecord {
    pub id: String,
    pub styles: Vec<String>,
    pub text_styles: Vec<String>,
}

/// A `click … href` statement.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinkRecord {
    pub id: String,
    pub url: String,
    pub target: Option<String>,
}

/// A `click … callback` or `call` statement.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CallbackRecord {
    pub id: String,
    pub name: String,
    pub args: Option<String>,
}

/// An error a builder reports: the render fails.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BuildError {
    pub message: String,
    /// A limit error (`maxNodes`, `maxEdges`, `maxDepth`).
    pub limit: bool,
}

impl BuildError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        BuildError {
            message: message.into(),
            limit: false,
        }
    }

    pub(crate) fn limit(message: impl Into<String>) -> Self {
        BuildError {
            message: message.into(),
            limit: true,
        }
    }
}

pub(crate) type BuildResult<T = ()> = Result<T, BuildError>;

/// What the base reads and writes of a dialect's vertex (`FlowVertexRecord`).
pub(crate) trait VertexRecord {
    fn ast(&self) -> &str;
    fn set_ast(&mut self, ast: String);
    fn classes_mut(&mut self) -> &mut Vec<String>;
    /// `click` URL as written (trimmed), and its target.
    fn set_link(&mut self, url: &str, target: Option<&str>);
}

/// An insertion-ordered map of vertices by id, as a JavaScript `Map`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Vertices<V> {
    pub list: Vec<V>,
    index: HashMap<String, usize>,
}

impl<V> Vertices<V> {
    pub(crate) fn get(&self, id: &str) -> Option<&V> {
        self.index.get(id).map(|&k| &self.list[k])
    }

    pub(crate) fn get_mut(&mut self, id: &str) -> Option<&mut V> {
        self.index.get(id).map(|&k| &mut self.list[k])
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.index.contains_key(id)
    }

    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub(crate) fn insert(&mut self, id: &str, v: V) -> &mut V {
        let k = self.list.len();
        self.list.push(v);
        self.index.insert(id.to_string(), k);
        &mut self.list[k]
    }
}

/// The parse limits a builder is made with (`flowBuilderLimits`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct BuilderLimits {
    pub max_edges: usize,
    pub max_nodes: usize,
    pub inherit_dir: bool,
}

/// `FlowBuilderBase`: what every dialect's model has, in v12 FlowDB order.
#[derive(Debug, Clone)]
pub(crate) struct BuilderBase<V, X> {
    pub direction: String,
    pub vertices: Vertices<V>,
    pub edges: Vec<EdgeRecord<X>>,
    pub classes: Vec<ClassRecord>,
    class_index: HashMap<String, usize>,
    /// `[id, tooltip]` in the order the ids first got one.
    pub tooltips: Vec<(String, String)>,
    tooltip_index: HashMap<String, usize>,
    pub links: Vec<LinkRecord>,
    pub callbacks: Vec<CallbackRecord>,
    pub default_interpolate: Option<String>,
    pub default_style: Option<Vec<String>>,
    pub acc_title: String,
    pub acc_descr: String,
    edge_by_id: HashMap<String, usize>,
    indexed: usize,
    user_ids: bool,
    pair_count: HashMap<(String, String), usize>,
    pub limits: BuilderLimits,
}

impl<V: VertexRecord, X: Default> BuilderBase<V, X> {
    pub(crate) fn new(limits: BuilderLimits) -> Self {
        BuilderBase {
            direction: "TB".into(),
            vertices: Vertices {
                list: Vec::new(),
                index: HashMap::new(),
            },
            edges: Vec::new(),
            classes: Vec::new(),
            class_index: HashMap::new(),
            tooltips: Vec::new(),
            tooltip_index: HashMap::new(),
            links: Vec::new(),
            callbacks: Vec::new(),
            default_interpolate: None,
            default_style: None,
            acc_title: String::new(),
            acc_descr: String::new(),
            edge_by_id: HashMap::new(),
            indexed: 0,
            user_ids: false,
            pair_count: HashMap::new(),
            limits,
        }
    }

    /// `atNodeLimit`: an error when the diagram is at its node limit.
    pub(crate) fn check_node_limit(&self) -> BuildResult {
        if self.vertices.len() < self.limits.max_nodes {
            return Ok(());
        }
        Err(BuildError::limit(format!(
            "Node limit exceeded: the diagram has more than {} nodes. The limit is set by the page or app that renders the diagram.",
            self.limits.max_nodes
        )))
    }

    /// `listed`: a block body's ids, each once and no blank one, and its direction.
    pub(crate) fn listed(&self, list: &[DocItem]) -> (Vec<String>, Option<String>) {
        let mut seen = std::collections::HashSet::new();
        let mut node_list = Vec::new();
        let mut dir = None;
        let mut add = |item: &str| {
            if !js_trim(item).is_empty() && seen.insert(item.to_string()) {
                node_list.push(item.to_string());
            }
        };
        for entry in list {
            match entry {
                DocItem::Str(s) => add(s),
                DocItem::Dir(d) => dir = Some(d.clone()),
                DocItem::List(l) => l.iter().for_each(|s| add(s)),
            }
        }
        if dir.is_none() && self.limits.inherit_dir {
            dir = Some(self.direction.clone());
        }
        (node_list, dir)
    }

    /// Whether `id` names an edge.
    pub(crate) fn has_edge(&mut self, id: &str) -> bool {
        self.edge_named(id).is_some()
    }

    /// The index of the edge `id` names (the first one given it).
    pub(crate) fn edge_named(&mut self, id: &str) -> Option<usize> {
        if !self.user_ids && !id.starts_with("L_") {
            return None;
        }
        while self.indexed < self.edges.len() {
            let e = &self.edges[self.indexed];
            if !self.edge_by_id.contains_key(&e.id) {
                self.edge_by_id.insert(e.id.clone(), self.indexed);
            }
            self.indexed += 1;
        }
        self.edge_by_id.get(id).copied()
    }

    /// `edgeData`: an edge's typed `@{ … }` keys; others are dropped (with a warning).
    pub(crate) fn edge_data(&mut self, edge: usize, doc: &Map) {
        let e = &mut self.edges[edge];
        match doc.get("animate") {
            Some(Value::Bool(b)) => e.animate = Some(*b),
            Some(Value::Str(s)) if s == "true" || s == "false" => e.animate = Some(s == "true"),
            _ => {}
        }
        if let Some(Value::Str(s)) = doc.get("animation") {
            if s == "fast" || s == "slow" {
                e.animation = Some(s.clone());
            }
        }
        if let Some(Value::Str(s)) = doc.get("curve") {
            e.interpolate = Some(s.clone());
        }
    }

    fn add_single_link(
        &mut self,
        start: &str,
        end: &str,
        info: &LinkInfo,
        id: Option<&str>,
        ast: String,
    ) {
        let mut edge = EdgeRecord {
            id: String::new(),
            ast,
            is_user_defined_id: false,
            start: start.to_string(),
            end: end.to_string(),
            ty: info.ty.clone(),
            stroke: info.stroke.clone(),
            length: info.length.map(|l| l.min(10)),
            text: String::new(),
            label_type: LabelType::Text,
            classes: Vec::new(),
            style: None,
            interpolate: None,
            animate: None,
            animation: None,
            ext: X::default(),
        };
        if let Some(i) = &self.default_interpolate {
            edge.interpolate = Some(i.clone());
        }
        if let Some(t) = &info.text {
            edge.text = unquote_label(js_trim(&t.text)).to_string();
            edge.label_type = t.ty;
        }
        let key = (start.to_string(), end.to_string());
        let count = self.pair_count.get(&key).copied().unwrap_or(0);
        match id {
            Some(id) if !self.has_edge(id) => {
                edge.id = id.to_string();
                edge.is_user_defined_id = true;
                self.user_ids = true;
            }
            _ => edge.id = format!("L_{start}_{end}_{}", if count == 0 { 0 } else { count + 1 }),
        }
        self.edges.push(edge);
        self.pair_count.insert(key, count + 1);
    }

    /// v12 `addLink`: every start to every end; the user id goes to the last-start/first-end
    /// pair. `ast_for` hands out each edge's AST id.
    pub(crate) fn add_link(
        &mut self,
        starts: &[String],
        ends: &[String],
        info: &LinkInfo,
        mut ast_for: impl FnMut(&str, &str) -> String,
    ) -> BuildResult {
        let max = self.limits.max_edges;
        let wanted = self.edges.len() + starts.len() * ends.len();
        if wanted > max {
            return Err(BuildError::limit(format!(
                "Edge limit exceeded: the diagram asks for {wanted} edges, but the limit is {max}. The limit is set by the page or app that renders the diagram."
            )));
        }
        let id = info.id.as_ref().map(|s| s.replacen('@', "", 1));
        let last_start = starts.last();
        let first_end = ends.first();
        for start in starts {
            for end in ends {
                let own = (Some(start) == last_start && Some(end) == first_end)
                    .then_some(id.as_deref())
                    .flatten();
                let ast = ast_for(start, end);
                self.add_single_link(start, end, info, own, ast);
            }
        }
        Ok(())
    }

    /// The edge `edges[pos]`: only canonical integers hit one.
    fn edge_at(&self, pos: &str) -> BuildResult<usize> {
        let canonical = pos == "0"
            || (!pos.is_empty()
                && !pos.starts_with('0')
                && pos.bytes().all(|b| b.is_ascii_digit()));
        let k = if canonical {
            pos.parse::<usize>().ok()
        } else {
            None
        };
        match k {
            Some(k) if k < self.edges.len() => Ok(k),
            _ => Err(BuildError::new(format!(
                "linkStyle {pos} refers to a link that does not exist."
            ))),
        }
    }

    /// v12 `updateLinkInterpolate`.
    pub(crate) fn update_link_interpolate(
        &mut self,
        positions: &[String],
        interpolate: &str,
    ) -> BuildResult {
        for pos in positions {
            if pos == "default" {
                self.default_interpolate = Some(interpolate.to_string());
            } else {
                let k = self.edge_at(pos)?;
                self.edges[k].interpolate = Some(interpolate.to_string());
            }
        }
        Ok(())
    }

    /// v12 `updateLink`.
    pub(crate) fn update_link(&mut self, positions: &[String], style: &[String]) -> BuildResult {
        // `style` is one array shared by every position: `fill:none` is pushed onto it once
        // the first edge takes it, and every edge sees the result.
        let mut style = style.to_vec();
        let mut takers: Vec<usize> = Vec::new();
        let mut default = false;
        for pos in positions {
            if pos == "default" {
                default = true;
                continue;
            }
            let k = self.edge_at(pos)?;
            takers.push(k);
            if !style.is_empty() && !style.iter().any(|s| s.starts_with("fill")) {
                style.push("fill:none".into());
            }
        }
        if default {
            self.default_style = Some(style.clone());
        }
        for k in takers {
            self.edges[k].style = Some(style.clone());
        }
        Ok(())
    }

    /// `addClass`.
    pub(crate) fn add_class(&mut self, ids: &str, styles: &[String]) {
        let joined = styles.join(",");
        let style: Vec<String> = if joined.contains("\\,") || joined.contains("§§§") {
            joined
                .replace("\\,", "§§§")
                .replace(',', ";")
                .replace("§§§", ",")
                .split(';')
                .map(str::to_string)
                .collect()
        } else {
            joined.split([',', ';']).map(str::to_string).collect()
        };
        for id in ids.split(',') {
            let k = match self.class_index.get(id) {
                Some(&k) => k,
                None => {
                    self.classes.push(ClassRecord {
                        id: id.to_string(),
                        ..Default::default()
                    });
                    self.class_index
                        .insert(id.to_string(), self.classes.len() - 1);
                    self.classes.len() - 1
                }
            };
            let def = &mut self.classes[k];
            for s in &style {
                if s.contains("color") {
                    def.text_styles.push(s.replacen("fill", "bgFill", 1));
                }
                def.styles.push(s.clone());
            }
        }
    }

    /// `setDirection`.
    pub(crate) fn set_direction(&mut self, dir: &str) {
        let mut d = js_trim(dir).to_string();
        if d.contains('<') {
            d = "RL".into();
        }
        if d.contains('^') {
            d = "BT".into();
        }
        if d.contains('>') {
            d = "LR".into();
        }
        if d.contains('v') {
            d = "TB".into();
        }
        if d == "TD" {
            d = "TB".into();
        }
        self.direction = d;
    }

    /// `setTooltip`.
    pub(crate) fn set_tooltip(&mut self, ids: &str, tooltip: &str) {
        for id in ids.split(',') {
            match self.tooltip_index.get(id) {
                Some(&k) => self.tooltips[k].1 = tooltip.to_string(),
                None => {
                    self.tooltip_index
                        .insert(id.to_string(), self.tooltips.len());
                    self.tooltips.push((id.to_string(), tooltip.to_string()));
                }
            }
        }
    }

    /// `setAccTitle`.
    pub(crate) fn set_acc_title(&mut self, text: &str) {
        self.acc_title = text
            .trim_start_matches(|c: char| crate::v13::core::svg::style::is_js_space(c))
            .to_string();
    }

    /// `setAccDescription`: `\n\s+` → `\n`.
    pub(crate) fn set_acc_description(&mut self, text: &str) {
        let mut out = String::with_capacity(text.len());
        let mut it = text.chars().peekable();
        while let Some(c) = it.next() {
            if c == '\n'
                && it
                    .peek()
                    .is_some_and(|&d| crate::v13::core::svg::style::is_js_space(d))
            {
                out.push('\n');
                while it
                    .peek()
                    .is_some_and(|&d| crate::v13::core::svg::style::is_js_space(d))
                {
                    it.next();
                }
            } else {
                out.push(c);
            }
        }
        self.acc_descr = out;
    }
}

/// A dialect's model builder, as the family's parser drives it (`FlowParserBuilder`).
pub(crate) trait FlowBuilder {
    type Vertex: VertexRecord;
    type EdgeExt: Default;
    fn base(&mut self) -> &mut BuilderBase<Self::Vertex, Self::EdgeExt>;
    fn base_ref(&self) -> &BuilderBase<Self::Vertex, Self::EdgeExt>;
    /// v12 `addVertex`: create the vertex `id` if new, then apply `parts`.
    fn add_vertex(&mut self, id: &str, ast: &str, parts: VertexParts) -> BuildResult;
    /// The classes of the container (a subgraph, a flow) with the id `id`.
    fn container_classes(&mut self, id: &str) -> Option<&mut Vec<String>>;

    /// `setClass`.
    fn set_class(&mut self, ids: &str, class_name: &str) {
        for id in ids.split(',') {
            if let Some(v) = self.base().vertices.get_mut(id) {
                v.classes_mut().push(class_name.to_string());
            }
            if let Some(k) = self.base().edge_named(id) {
                self.base().edges[k].classes.push(class_name.to_string());
            }
            if let Some(c) = self.container_classes(id) {
                c.push(class_name.to_string());
            }
        }
    }

    /// `setLink`.
    fn set_link(&mut self, ids: &str, url: &str, target: Option<&str>) {
        let trimmed = js_trim(url).to_string();
        for id in ids.split(',') {
            self.base().links.push(LinkRecord {
                id: id.to_string(),
                url: trimmed.clone(),
                target: target.map(str::to_string),
            });
            if let Some(v) = self.base().vertices.get_mut(id) {
                v.set_link(&trimmed, target);
            }
        }
        self.set_class(ids, "clickable");
    }

    /// `setClickEvent`.
    fn set_click_event(&mut self, ids: &str, name: &str, args: Option<&str>) {
        for id in ids.split(',') {
            self.base().callbacks.push(CallbackRecord {
                id: id.to_string(),
                name: name.to_string(),
                args: args.map(str::to_string),
            });
        }
        self.set_class(ids, "clickable");
    }
}
