//! `diagram-flowchart/src/parser/` (`lexer.ts`, `parser.ts`, `model.ts`, `detect.ts`,
//! `shapes.ts`): flowchart's dialect of the flow family (`shared::parser::flow`): its keywords,
//! links and edge text, blanks and `}\s*\n`; `subgraph … end`; how it reads `@{ … }`; and its
//! model builder (v12's FlowDB for vertices and subgraphs).

use std::collections::{HashMap, HashSet};

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::embed::{closing_line, EmbeddedBlock};
use crate::v13::core::parser_kit::chars::is_blank;
use crate::v13::core::parser_kit::source_view::{SourceView, SourceViewOptions};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::js_trim;
use crate::v13::shared::layout::pin::{read_pin, PinValues};
use crate::v13::shared::parser::flow::kinds::{
    flow_chars, is_valid_shape, state as S, Tail, ELLIPSE_STOP, K,
};
use crate::v13::shared::parser::flow::lexer::{FlowLexer, LexDialect, Token};
use crate::v13::shared::parser::flow::model::{
    count_char, js_string_of, shape_data_label, unquote_label, BuildError, BuildResult,
    BuilderBase, BuilderLimits, DocItem, EdgeRecord, FlowBuilder, LabelText, LabelType, LinkInfo,
    VertexParts, VertexRecord,
};
use crate::v13::shared::parser::flow::parser::{
    builder_limits, truthy, yaml_map, FlowParser, ParseDialect,
};
use crate::Result;

/// `subgraph`.
pub(crate) const SUBGRAPH: K = K::Own(0);
/// `mermaid` opening an embedded block.
const EMBED: K = K::Own(1);
const EMBED_OPEN: K = K::Own(2);
const EMBED_BODY: K = K::Own(3);
const EMBED_END: K = K::Own(4);

// ---- the lexer ---------------------------------------------------------------------------------

static CHARS: [u8; 128] = flow_chars(false, true, b"a@c\"h_sdlifge");

static KEYWORDS: [(&str, K, Tail); 10] = [
    ("style", K::Style, Tail::None),
    ("swimlane-beta", K::Graph, Tail::Graph),
    ("subgraph", SUBGRAPH, Tail::None),
    ("default", K::Default, Tail::None),
    ("linkStyle", K::LinkStyle, Tail::None),
    ("interpolate", K::Interpolate, Tail::None),
    ("flowchart-elk", K::Graph, Tail::Graph),
    ("flowchart", K::Graph, Tail::Graph),
    ("graph", K::Graph, Tail::Graph),
    ("end", K::EndKw, Tail::Spaces),
];

/// Flowchart's own lexer state.
pub(crate) struct FlowchartLex {
    from: usize,
    embed_brace: Option<usize>,
}

fn is_nl(c: u8) -> bool {
    c == b'\n' || c == b'\r'
}

/// `\s*` then the link pattern at `q`: the end, if it matches.
fn re_link(lx: &FlowLexer<'_, FlowchartLex>, q: usize, line: u8) -> Option<usize> {
    let j = lx.spaces(q);
    let mut k = j;
    if matches!(lx.b(k), b'x' | b'o' | b'<') {
        k += 1;
    }
    let e = match line {
        // `[xo<]?--+[-xo>]` and `[xo<]?==+[=xo>]`.
        b'-' | b'=' => {
            let mut d = k;
            while lx.b(d) == line {
                d += 1;
            }
            let run = d - k;
            if run >= 2 && matches!(lx.b(d), b'x' | b'o' | b'>') {
                d + 1
            } else if run >= 3 {
                d
            } else {
                return None;
            }
        }
        // `[xo<]?-?\.+-[xo>]?`.
        _ => {
            let mut d = k;
            if lx.b(d) == b'-' && lx.b(d + 1) == b'.' {
                d += 1;
            }
            let dots = d;
            while lx.b(d) == b'.' {
                d += 1;
            }
            if d == dots || lx.b(d) != b'-' {
                return None;
            }
            d += 1;
            if matches!(lx.b(d), b'x' | b'o' | b'>') {
                d += 1;
            }
            d
        }
    };
    Some(lx.spaces(e))
}

/// `\s*[xo<]?==\s*` and `\s*[xo<]?-\.\s*`.
fn re_start(lx: &FlowLexer<'_, FlowchartLex>, q: usize, open: &[u8]) -> Option<usize> {
    let j = lx.spaces(q);
    let mut k = j;
    if matches!(lx.b(k), b'x' | b'o' | b'<') {
        k += 1;
    }
    if !lx.text[k..].starts_with(open) {
        return None;
    }
    Some(lx.spaces(k + open.len()))
}

/// `\s*~~~+\s*`.
fn re_invis(lx: &FlowLexer<'_, FlowchartLex>, q: usize) -> Option<usize> {
    let j = lx.spaces(q);
    let mut k = j;
    while lx.b(k) == b'~' {
        k += 1;
    }
    (k - j >= 3).then(|| lx.spaces(k))
}

impl FlowchartLex {
    fn link_char(lx: &mut FlowLexer<'_, Self>, q: usize) -> u8 {
        let j = lx.skip_ws(q);
        let d = lx.b(j);
        if matches!(d, b'x' | b'o' | b'<') {
            lx.b(j + 1)
        } else {
            d
        }
    }

    fn invis_ahead(lx: &mut FlowLexer<'_, Self>, q: usize) -> bool {
        let j = lx.skip_ws(q);
        lx.b(j) == b'~'
    }

    fn invis_link(lx: &mut FlowLexer<'_, Self>) -> bool {
        let p = lx.p;
        if !Self::invis_ahead(lx, p) {
            return false;
        }
        match re_invis(lx, p) {
            Some(e) => {
                lx.emit(K::Link, p, e);
                true
            }
            None => false,
        }
    }

    fn dash_link(lx: &mut FlowLexer<'_, Self>, p: usize, k: usize) -> bool {
        let mut dashes = k + 1;
        while dashes < lx.n && lx.text[dashes] == b'-' {
            dashes += 1;
        }
        let len = dashes - k;
        if len >= 2 {
            let tail = lx.b(dashes);
            if matches!(tail, b'>' | b'x' | b'o') {
                let e = lx.skip_ws(dashes + 1);
                lx.emit(K::Link, p, e);
                return true;
            }
            if len >= 3 {
                let e = lx.skip_ws(dashes);
                lx.emit(K::Link, p, e);
                return true;
            }
            let e = lx.skip_ws(dashes);
            lx.push_state(S::EDGE_TEXT);
            lx.emit(K::StartLink, p, e);
            return true;
        }
        if let Some(e) = re_link(lx, p, b'.') {
            lx.emit(K::Link, p, e);
            return true;
        }
        if let Some(e) = re_start(lx, p, b"-.") {
            lx.push_state(S::DOTTED_EDGE_TEXT);
            lx.emit(K::StartLink, p, e);
            return true;
        }
        false
    }

    /// `mermaid` opening a block (ADR-15).
    fn embed_opener(lx: &mut FlowLexer<'_, Self>) -> bool {
        let p = lx.p;
        if !lx.text[p..].starts_with(b"mermaid") || !is_blank(lx.c(p + 7)) {
            return false;
        }
        let mut b = p;
        while b > lx.d.from && is_blank(u32::from(lx.text[b - 1])) {
            b -= 1;
        }
        if b > lx.d.from && !is_nl(lx.text[b - 1]) && lx.text[b - 1] != b';' {
            return false;
        }
        let mut e = p;
        while e < lx.n && !is_nl(lx.text[e]) {
            e += 1;
        }
        // `openerBrace`.
        let mut last = e - 1;
        while last > p + 7 && is_blank(u32::from(lx.text[last])) {
            last -= 1;
        }
        if lx.text[last] != b'{' {
            return false;
        }
        let mut id = p + 7;
        while id < last && is_blank(u32::from(lx.text[id])) {
            id += 1;
        }
        if id == last {
            return false;
        }
        lx.d.embed_brace = Some(last);
        lx.token(EMBED, 7)
    }

    /// `embedBody`: the opener's `{`, the body as one token, then the `}` that closes it.
    fn embed_body(lx: &mut FlowLexer<'_, Self>) -> bool {
        let p = lx.p;
        lx.d.embed_brace = None;
        lx.emit(EMBED_OPEN, p, p + 1);
        let mut s = p + 1;
        while s < lx.len && !is_nl(lx.text[s]) {
            s += 1;
        }
        if lx.b(s) == b'\r' && lx.b(s + 1) == b'\n' {
            s += 1;
        }
        let s = (s + 1).min(lx.len);
        let line = closing_line(&lx.text, s, lx.len);
        lx.emit(EMBED_BODY, s, line.unwrap_or(lx.len));
        if let Some(line) = line {
            let mut a = line;
            while is_blank(lx.c(a)) {
                a += 1;
            }
            lx.emit(EMBED_END, a, a + 1);
        }
        true
    }
}

impl LexDialect for FlowchartLex {
    fn chars() -> &'static [u8; 128] {
        &CHARS
    }

    fn keywords() -> &'static [(&'static str, K, Tail)] {
        &KEYWORDS
    }

    const TRIM: bool = true;

    fn initial(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool {
        if let Some(brace) = lx.d.embed_brace {
            if lx.p >= brace {
                if lx.p == brace {
                    return Self::embed_body(lx);
                }
                lx.d.embed_brace = None;
            }
        }
        if lx.first_graph && lx.text[lx.p..].starts_with(b"swimlane") {
            let after = lx.text.get(lx.p + 8).copied();
            if after.is_none_or(|a| matches!(a, b';' | b'<' | b'>' | b'^') || lx.space_at(lx.p + 8))
            {
                return lx.graph(8);
            }
        }
        if c == u32::from(b'm') && Self::embed_opener(lx) {
            return true;
        }
        lx.family_initial(c)
    }

    fn link(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool {
        let p = lx.p;
        let mut k = lx.skip_ws(p);
        let first = lx.b(k);
        if matches!(first, b'x' | b'o' | b'<') {
            k += 1;
        }
        let d = lx.b(k);
        if d == b'-' {
            return Self::dash_link(lx, p, k);
        }
        if d == b'=' {
            if let Some(e) = re_link(lx, p, b'=') {
                lx.emit(K::Link, p, e);
                return true;
            }
            if let Some(e) = re_start(lx, p, b"==") {
                lx.push_state(S::THICK_EDGE_TEXT);
                lx.emit(K::StartLink, p, e);
                return true;
            }
        } else if d == b'.' {
            if let Some(e) = re_link(lx, p, b'.') {
                lx.emit(K::Link, p, e);
                return true;
            }
        }
        first == b'~'
            && c != u32::from(b'-')
            && c != u32::from(b'=')
            && c != u32::from(b'.')
            && Self::invis_link(lx)
    }

    fn blank_rule(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool {
        if !crate::v13::core::parser_kit::chars::is_space(c) {
            return false;
        }
        let mut c = c;
        // v12 rewrote `}\s*\n` to `}\n` before lexing.
        if lx.p > lx.d.from && lx.b(lx.p - 1) == b'}' {
            let mut nl = None;
            let mut j = lx.p;
            while j < lx.n {
                let l = crate::v13::core::parser_kit::chars::space_len(&lx.text, j);
                if l == 0 {
                    break;
                }
                if is_nl(lx.text[j]) {
                    nl = Some(j);
                }
                j += l;
            }
            if let Some(mut nl) = nl.filter(|&nl| nl > lx.p) {
                if lx.text[nl] == b'\n' && lx.text[nl - 1] == b'\r' {
                    nl -= 1;
                }
                lx.p = nl;
                lx.ws_from = None;
                c = u32::from(lx.text[nl]);
            }
        }
        if Self::link(lx, c) {
            return true;
        }
        if let Some(e) = lx.newline_end(lx.p) {
            lx.emit(K::Newline, lx.p, e);
            return true;
        }
        let mut e = lx.p + crate::v13::core::parser_kit::chars::space_len(&lx.text, lx.p).max(1);
        while e < lx.n {
            let l = crate::v13::core::parser_kit::chars::space_len(&lx.text, e);
            if l == 0 || is_nl(lx.text[e]) {
                break;
            }
            e += l;
        }
        lx.emit(K::Space, lx.p, e);
        true
    }

    fn edge_text(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool {
        match lx.state {
            S::THICK_EDGE_TEXT => edge_text_of(lx, c, b'=', None),
            S::DOTTED_EDGE_TEXT => edge_text_of(lx, c, b'.', Some(b'-')),
            _ => edge_text_of(lx, c, b'-', None),
        }
    }

    fn label_token(lx: &mut FlowLexer<'_, Self>, c: u32) -> Option<bool> {
        ((c == u32::from(b'~') || crate::v13::core::parser_kit::chars::is_space(c))
            && Self::invis_link(lx))
        .then_some(true)
    }

    fn ellipse_run(lx: &mut FlowLexer<'_, Self>, q: usize) -> usize {
        let mut q = q;
        while q < lx.n {
            let ch = lx.text[q];
            if lx.class(u32::from(ch), ELLIPSE_STOP) || (ch == b'"' && lx.is_quote(q)) {
                break;
            }
            if (ch == b'-' || ch == b'/') && lx.b(q + 1) == b')' {
                break;
            }
            let space = lx.space_at(q);
            if (ch == b'~' || space) && Self::invis_ahead(lx, q) && re_invis(lx, q).is_some() {
                break;
            }
            if space {
                q = lx.blank_run_after(q);
                continue;
            }
            q += 1;
        }
        q
    }
}

/// Edge text of a link opened with `a` (`-`, `=` or `.`); `b` also closes a dotted one.
fn edge_text_of(lx: &mut FlowLexer<'_, FlowchartLex>, c: u32, a: u8, b: Option<u8>) -> bool {
    let p = lx.p;
    if c == u32::from(b'"') && lx.is_quote(p) {
        lx.quote();
        return true;
    }
    let link_kind = if a == b'.' { b'.' } else { a };
    let d = FlowchartLex::link_char(lx, p);
    if d == a || Some(d) == b {
        if let Some(e) = re_link(lx, p, link_kind) {
            lx.pop_state();
            lx.emit(K::Link, p, e);
            return true;
        }
    }
    if c == u32::from(a) && (a != b'-' || lx.b(p + 1) == b'-') {
        return false;
    }
    let mut q = p + 1;
    while q < lx.n {
        let ch = lx.text[q];
        if ch == b'"' && lx.is_quote(q) {
            break;
        }
        if ch == a {
            if a != b'-' || lx.b(q + 1) == b'-' {
                break;
            }
        } else {
            let space = lx.space_at(q);
            if matches!(ch, b'x' | b'o' | b'<') || Some(ch) == b || space {
                let dd = FlowchartLex::link_char(lx, q);
                if (dd == a || Some(dd) == b) && re_link(lx, q, link_kind).is_some() {
                    break;
                }
                if space {
                    q = lx.blank_run_after(q);
                    continue;
                }
            }
        }
        q += 1;
    }
    lx.emit(K::EdgeText, p, q);
    true
}

// ---- the model ---------------------------------------------------------------------------------

/// `FlowVertex`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct FlowVertex {
    pub id: String,
    /// AST id of the vertex's first mention, e.g. `n:A`.
    pub ast: String,
    pub text: String,
    pub label_type: LabelType,
    /// v12 vertex type: a bracket shape (`square`, `round`, …) or a `@{ shape }` name.
    pub ty: Option<String>,
    pub styles: Vec<String>,
    pub classes: Vec<String>,
    pub props: Vec<(String, String)>,
    pub link: Option<String>,
    pub link_target: Option<String>,
    pub icon: Option<String>,
    pub form: Option<String>,
    pub pos: Option<String>,
    pub img: Option<String>,
    pub constraint: Option<String>,
    pub pin: Option<PinValues>,
    pub metadata: Option<Map>,
    pub asset_width: Option<f64>,
    pub asset_height: Option<f64>,
    pub folded: bool,
}

impl VertexRecord for FlowVertex {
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

/// Flowchart's edge fields besides the family's.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct EdgeExt {
    /// `@{ step }`: a positive safe integer.
    pub step: Option<f64>,
}

pub(crate) type FlowEdge = EdgeRecord<EdgeExt>;

/// `FlowModelSubgraph`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct FlowSubgraph {
    pub id: String,
    pub ast: String,
    pub title: String,
    pub label_type: LabelType,
    /// Member ids in the order v12 lists them.
    pub nodes: Vec<String>,
    pub classes: Vec<String>,
    pub dir: Option<String>,
    pub metadata: Option<Map>,
}

/// `FlowModel`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct FlowModel {
    /// `TB`, `BT`, `LR` or `RL`.
    pub direction: String,
    pub vertices: Vec<FlowVertex>,
    pub edges: Vec<FlowEdge>,
    pub default_interpolate: Option<String>,
    pub default_style: Option<Vec<String>>,
    pub classes: Vec<crate::v13::shared::parser::flow::model::ClassRecord>,
    pub subgraphs: Vec<FlowSubgraph>,
    pub tooltips: Vec<(String, String)>,
    pub title: Option<String>,
    /// A `swimlane-beta` diagram.
    pub swimlane: bool,
    pub acc_title: String,
    pub acc_descr: String,
    /// The embedded diagram blocks, in source order; each is a vertex too.
    pub embeds: Vec<EmbeddedBlock>,
}

const INTERNAL_METADATA_KEYS: [&str; 3] = ["laneRole", "laneIndex", "drawnExtent"];

/// `{ ...a, ...b }` of two YAML maps.
fn merged(a: Option<&Map>, b: &Map) -> Map {
    let mut out = a.cloned().unwrap_or_default();
    for (k, v) in b.iter() {
        out.insert(k, v.clone());
    }
    out
}

/// `FlowBuilder`: one parse's model, in v12 FlowDB order.
pub(crate) struct Builder {
    base: BuilderBase<FlowVertex, EdgeExt>,
    subgraphs: Vec<FlowSubgraph>,
    subgraph_by_id: HashMap<String, usize>,
    members: HashMap<String, String>,
    sub_count: usize,
    fold_ids: HashSet<String>,
    embeds: Vec<EmbeddedBlock>,
    block_ids: HashSet<String>,
    /// The vertices given a label or a type of their own (`shapedAt`).
    shaped: HashSet<String>,
}

impl FlowBuilder for Builder {
    type Vertex = FlowVertex;
    type EdgeExt = EdgeExt;

    fn base(&mut self) -> &mut BuilderBase<FlowVertex, EdgeExt> {
        &mut self.base
    }

    fn base_ref(&self) -> &BuilderBase<FlowVertex, EdgeExt> {
        &self.base
    }

    fn container_classes(&mut self, id: &str) -> Option<&mut Vec<String>> {
        let k = *self.subgraph_by_id.get(id)?;
        Some(&mut self.subgraphs[k].classes)
    }

    fn add_vertex(&mut self, id: &str, ast: &str, parts: VertexParts) -> BuildResult {
        if js_trim(id).is_empty() {
            return Ok(());
        }
        let doc = match &parts.data {
            Some(Some(m)) => {
                let mut d = m.clone();
                for key in INTERNAL_METADATA_KEYS {
                    d.remove(key);
                }
                Some(d)
            }
            _ => None,
        };
        if let (Some(&k), Some(doc)) = (self.subgraph_by_id.get(id), &doc) {
            if !doc.is_empty() {
                let sg = &mut self.subgraphs[k];
                sg.metadata = Some(merged(sg.metadata.as_ref(), doc));
            }
            return Ok(());
        }
        if let Some(e) = self.base.edge_named(id) {
            if let Some(doc) = &doc {
                self.base.edge_data(e, doc);
                if let Some(Value::Num(step)) = doc.get("step") {
                    let step = *step;
                    if step.fract() == 0.0 && step.abs() <= 9007199254740991.0 && step > 0.0 {
                        self.base.edges[e].ext.step = Some(step);
                    }
                }
            }
            return Ok(());
        }
        if doc
            .as_ref()
            .is_some_and(|d| d.get("view").and_then(Value::as_str) == Some("collapsed"))
        {
            self.fold_ids.insert(id.to_string());
        }
        if !self.base.vertices.has(id) {
            self.base.check_node_limit()?;
            self.base.vertices.insert(
                id,
                FlowVertex {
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
        // `applyParts`.
        if (parts.label.is_some() || parts.ty.is_some()) && parts.ty.as_deref() != Some("embed") {
            self.shaped.insert(id.to_string());
        }
        if let Some(label) = &parts.label {
            vertex.label_type = label.ty;
            vertex.text = unquote_label(js_trim(&label.text)).to_string();
        }
        if let Some(ty) = &parts.ty {
            vertex.ty = Some(ty.clone());
        }
        if let Some(styles) = &parts.styles {
            vertex.styles.extend(styles.iter().cloned());
        }
        if let Some((k, v)) = &parts.props {
            match vertex.props.iter_mut().find(|(pk, _)| pk == k) {
                Some(p) => p.1 = v.clone(),
                None => vertex.props.push((k.clone(), v.clone())),
            }
        }
        let Some(doc) = doc else { return Ok(()) };
        vertex.metadata = Some(merged(vertex.metadata.as_ref(), &doc));
        // `vertexShape`.
        if let Some(shape) = doc.get("shape").filter(|v| v.truthy()) {
            match shape {
                Value::Str(s) if *s != s.to_lowercase() || s.contains('_') => {
                    return Err(BuildError::new(format!(
                        "No such shape: {s}. Shape names should be lowercase."
                    )))
                }
                Value::Str(s) if !is_valid_shape(s) => {
                    return Err(BuildError::new(format!("No such shape: {s}.")))
                }
                Value::Str(s) => vertex.ty = Some(s.clone()),
                v => {
                    return Err(BuildError::new(format!(
                        "No such shape: {}.",
                        js_string_of(v)
                    )))
                }
            }
        }
        // `applyVertexDoc`.
        let doc_label = doc.get("label").and_then(Value::as_str).map(str::to_string);
        if truthy(doc.get("label")) {
            let (text, ty) = shape_data_label(
                &js_string_of(doc.get("label").unwrap_or(&Value::Null)),
                doc.get("labelType"),
            );
            vertex.text = text;
            vertex.label_type = ty;
        }
        for key in ["icon", "img"] {
            let Some(v) = doc.get(key).filter(|v| v.truthy()) else {
                continue;
            };
            let s = js_string_of(v);
            if key == "icon" {
                vertex.icon = Some(s);
            } else {
                vertex.img = Some(s);
            }
            if doc_label.as_deref().is_none_or(|l| js_trim(l).is_empty())
                && vertex.text == vertex.id
            {
                vertex.text = String::new();
            }
        }
        if truthy(doc.get("form")) {
            vertex.form = doc.get("form").map(js_string_of);
        }
        if truthy(doc.get("pos")) {
            vertex.pos = doc.get("pos").map(js_string_of);
        }
        if truthy(doc.get("constraint")) {
            vertex.constraint = doc.get("constraint").map(js_string_of);
        }
        let num = |k: &str| crate::v13::shared::config::readers::js_to_number(doc.get(k));
        let (w, h) = (num("w"), num("h"));
        if truthy(doc.get("w")) && w.is_finite() {
            vertex.asset_width = Some(w);
        }
        if truthy(doc.get("h")) && h.is_finite() {
            vertex.asset_height = Some(h);
        }
        // `vertexPin`: a value that is no pin is a warning.
        if let Ok(Some(values)) = read_pin(Some(&Value::Obj(doc))) {
            vertex.pin = Some(values);
        }
        Ok(())
    }
}

impl Builder {
    fn new(limits: BuilderLimits) -> Self {
        Builder {
            base: BuilderBase::new(limits),
            subgraphs: Vec::new(),
            subgraph_by_id: HashMap::new(),
            members: HashMap::new(),
            sub_count: 0,
            fold_ids: HashSet::new(),
            embeds: Vec::new(),
            block_ids: HashSet::new(),
            shaped: HashSet::new(),
        }
    }

    /// v12 `addSubGraph`; returns the subgraph id.
    fn add_subgraph(
        &mut self,
        id_text: Option<&LabelText>,
        same: bool,
        list: &[DocItem],
        title_text: Option<&LabelText>,
        ast_for: impl FnOnce(&str) -> String,
    ) -> String {
        let mut id = id_text.map(|t| js_trim(&t.text).to_string());
        if same
            && title_text.is_some_and(|t| {
                t.text
                    .chars()
                    .any(crate::v13::core::svg::style::is_js_space)
            })
        {
            id = None;
        }
        let (node_list, dir) = self.base.listed(list);
        let id = id.unwrap_or_else(|| format!("subGraph{}", self.sub_count));
        self.sub_count += 1;
        let nodes: Vec<String> = node_list
            .iter()
            .filter(|n| !self.members.contains_key(*n) && **n != id)
            .cloned()
            .collect();
        let subgraph = FlowSubgraph {
            ast: ast_for(&id),
            id: id.clone(),
            title: js_trim(title_text.map_or("", |t| t.text.as_str())).to_string(),
            label_type: match title_text {
                Some(t) => t.ty,
                None => LabelType::Markdown,
            },
            nodes,
            classes: Vec::new(),
            dir,
            metadata: None,
        };
        for n in &subgraph.nodes {
            self.members.insert(n.clone(), id.clone());
        }
        match self.subgraph_by_id.get(&id) {
            Some(&k) => self.subgraphs[k].nodes.extend(subgraph.nodes),
            None => {
                self.subgraph_by_id.insert(id.clone(), self.subgraphs.len());
                self.subgraphs.push(subgraph);
            }
        }
        id
    }

    /// `addEmbed`: a second block with an id is an error.
    fn add_embed(&mut self, block: EmbeddedBlock) -> BuildResult {
        if !self.block_ids.insert(block.id.clone()) {
            return Err(BuildError::new(format!(
                "Duplicate block id `{0}`: another `mermaid {0}` block has it. Give each block its own id.",
                block.id
            )));
        }
        self.embeds.push(block);
        Ok(())
    }

    /// `finish`: folds the blocks a fold names, before or after it, and refuses a block's id
    /// that names something else too.
    fn finish(&mut self) -> BuildResult {
        for b in &mut self.embeds {
            if self.subgraph_by_id.contains_key(&b.id) {
                return Err(BuildError::new(format!(
                    "Duplicate id `{0}`: a subgraph has the id of the `mermaid {0}` block. Give the block its own id.",
                    b.id
                )));
            }
            if self.shaped.contains(&b.id) {
                return Err(BuildError::new(format!(
                    "Duplicate id `{0}`: it names the `mermaid {0}` block, so it cannot also be a node with its own shape or label. Rename the node, or drop its shape and label to connect to the block.",
                    b.id
                )));
            }
            if self.fold_ids.contains(&b.id) {
                b.folded = true;
                if let Some(v) = self.base.vertices.get_mut(&b.id) {
                    v.folded = true;
                }
            }
        }
        Ok(())
    }

    fn model(self, title: Option<String>, swimlane: bool) -> FlowModel {
        let vertices = self.base.vertices.list;
        FlowModel {
            direction: self.base.direction,
            vertices,
            edges: self.base.edges,
            default_interpolate: self.base.default_interpolate,
            default_style: self.base.default_style,
            classes: self.base.classes,
            subgraphs: self.subgraphs,
            tooltips: self.base.tooltips,
            title,
            swimlane,
            acc_title: self.base.acc_title,
            acc_descr: self.base.acc_descr,
            embeds: self.embeds,
        }
    }
}

/// v12 `destructLink`.
pub(crate) fn destruct_link(end: &str, start: Option<&str>) -> LinkInfo {
    let arrow = |c: char| match c {
        '<' => "arrow_point",
        'x' => "arrow_cross",
        _ => "arrow_circle",
    };
    // `destructEndLink`.
    let str_ = js_trim(end);
    let mut line: &str = str_.get(..str_.len().saturating_sub(1)).unwrap_or("");
    let mut ty = "arrow_open".to_string();
    let last = str_.chars().last();
    let twin = match last {
        Some('x') => Some('x'),
        Some('>') => Some('<'),
        Some('o') => Some('o'),
        _ => None,
    };
    if let Some(t) = twin {
        ty = arrow(t).to_string();
        if str_.starts_with(t) {
            ty = format!("double_{ty}");
            line = line.get(1..).unwrap_or("");
        }
    }
    let mut stroke = "normal";
    let mut length = line.chars().count().saturating_sub(1);
    if line.starts_with('=') {
        stroke = "thick";
    }
    if line.starts_with('~') {
        stroke = "invisible";
    }
    let dots = count_char('.', line);
    if dots > 0 {
        stroke = "dotted";
        length = dots;
    }
    let info = LinkInfo {
        ty,
        stroke: stroke.into(),
        length: Some(length),
        text: None,
        id: None,
    };
    let Some(start) = start.filter(|s| !s.is_empty()) else {
        return info;
    };
    // `destructStartLink`.
    let mut s = js_trim(start);
    let mut sty = "arrow_open".to_string();
    if let Some(first @ ('<' | 'x' | 'o')) = s.chars().next() {
        sty = arrow(first).to_string();
        s = &s[1..];
    }
    let mut sstroke = "normal";
    if s.contains('=') {
        sstroke = "thick";
    }
    if s.contains('.') {
        sstroke = "dotted";
    }
    let invalid = LinkInfo {
        ty: "INVALID".into(),
        stroke: "INVALID".into(),
        ..Default::default()
    };
    if sstroke != info.stroke {
        return invalid;
    }
    if sty == "arrow_open" {
        sty = info.ty.clone();
    } else {
        if sty != info.ty {
            return invalid;
        }
        sty = format!("double_{sty}");
    }
    if sty == "double_arrow" {
        sty = "double_arrow_point".into();
    }
    LinkInfo {
        ty: sty,
        stroke: sstroke.into(),
        length: info.length,
        text: None,
        id: None,
    }
}

// ---- the parser --------------------------------------------------------------------------------

struct Frame {
    id: Option<LabelText>,
    title: Option<LabelText>,
    same: bool,
    list: Vec<DocItem>,
    collect: bool,
}

/// Flowchart's own parse state.
pub(crate) struct FlowchartParse {
    frames: Vec<Frame>,
    max_depth: usize,
}

type P<'a> = FlowParser<'a, FlowchartParse>;

impl ParseDialect for FlowchartParse {
    type B = Builder;
    const DATA_BLANKS: bool = true;

    fn is_keyword(k: K) -> bool {
        k == SUBGRAPH
    }

    fn destruct_link(end: &str, start: Option<&str>) -> LinkInfo {
        destruct_link(end, start)
    }

    fn block(p: &mut P<'_>, t: K) -> Result<bool> {
        if t != SUBGRAPH {
            return Ok(false);
        }
        p.i += 1;
        let mut id = None;
        let mut title = None;
        let mut same = false;
        let t = p.kind();
        if matches!(t, K::Newline | K::Semi | K::Eof) {
            p.i += 1;
        } else {
            p.expect(K::Space)?;
            id = Some(p.text_no_tags()?);
            same = true;
            if p.kind() == K::Sqs {
                p.i += 1;
                title = Some(p.text()?);
                same = false;
                p.expect(K::Sqe)?;
            }
            if !matches!(p.kind(), K::Newline | K::Semi | K::Eof) {
                return p.fail("a line break or `;`");
            }
            p.i += 1;
        }
        if same {
            title = id.clone();
        }
        let frame = Frame {
            id,
            title,
            same,
            list: std::mem::take(&mut p.list),
            collect: p.collect,
        };
        p.d.frames.push(frame);
        p.collect = true;
        if p.d.frames.len() == p.d.max_depth + 1 {
            return Err(limit_error(format!(
                "Subgraphs are nested {} deep here, over the limit of {}. The limit is set by the page or app that renders the diagram.",
                p.d.frames.len(),
                p.d.max_depth
            )));
        }
        Ok(true)
    }

    fn close_end(p: &mut P<'_>) -> Result<()> {
        let Some(frame) = p.d.frames.pop() else {
            return Err(syntax_error(
                p.src,
                p.at(p.i),
                "Unexpected `end`: there is no open subgraph to close. Remove it, or add a `subgraph` above.",
            ));
        };
        p.i += 1;
        close_subgraph(p, frame);
        Ok(())
    }

    fn close_open_blocks(p: &mut P<'_>) -> Result<()> {
        if !p.d.frames.is_empty() {
            return Err(syntax_error(
                p.src,
                p.src.len(),
                "Unclosed subgraph: this subgraph has no `end`. Add `end` to close it.",
            ));
        }
        Ok(())
    }

    fn own_statement(p: &mut P<'_>, t: K) -> Result<Option<DocItem>> {
        if t != EMBED {
            return Ok(None);
        }
        // `mermaid id["Title"] {` body `}`: a vertex with the block's id, and the block.
        let from = p.i;
        p.i += 1;
        p.expect(K::Space)?;
        let name = p.id_string()?;
        let mut label = None;
        if p.kind() == K::Sqs {
            p.i += 1;
            let title = p.text()?;
            p.expect(K::Sqe)?;
            label = Some(LabelText {
                text: title.text,
                ty: title.ty,
            });
        }
        while p.kind() == K::Space {
            p.i += 1;
        }
        p.expect(EMBED_OPEN)?;
        let body = p.expect(EMBED_BODY)?;
        if p.kind() != EMBED_END {
            return Err(syntax_error(
                p.src,
                p.at(from),
                format!("Unclosed block: the `mermaid {name}` block has no closing `}}`. Add `}}` on its own line to close it."),
            ));
        }
        p.i += 1;
        let parts = VertexParts {
            ty: Some("embed".into()),
            label: Some(label.unwrap_or_default()),
            ..Default::default()
        };
        let ast = p.node_ast(&name);
        p.db.add_vertex(&name, &ast, parts)
            .map_err(|e| p.build_error(e))?;
        let (start, end) = p.view.source_range(p.toks[body].start, p.toks[body].end);
        p.db.add_embed(EmbeddedBlock {
            id: name.clone(),
            start,
            end,
            folded: false,
        })
        .map_err(|e| p.build_error(e))?;
        p.node_mention(&name);
        p.separator()?;
        Ok(Some(DocItem::List(vec![name])))
    }

    fn shape_data(p: &mut P<'_>) -> Result<Option<Map>> {
        let at = p.at(p.i);
        let block = p.data_block()?;
        let value = p.read_data(&block, at)?;
        Ok(yaml_map(value))
    }
}

fn close_subgraph(p: &mut P<'_>, frame: Frame) {
    let list = std::mem::take(&mut p.list);
    let ids = &mut p.ids;
    let sg = p.db.add_subgraph(
        frame.id.as_ref(),
        frame.same,
        &list,
        frame.title.as_ref(),
        |name| ids.subgraph(name),
    );
    p.list = frame.list;
    p.collect = frame.collect;
    if p.collect {
        p.list.push(DocItem::Str(sg));
    }
}

/// `detectFlowchart`: whether the header is `swimlane` (or `swimlane-beta`).
pub(crate) fn is_swimlane(src: &str, start: usize) -> bool {
    let rest = &src[start..];
    if let Some(r) = rest.strip_prefix("swimlane-beta") {
        return !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
    }
    rest.strip_prefix("swimlane").is_some_and(|r| {
        !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

/// `parseFlowchart`.
pub(crate) fn parse(
    src: &str,
    pre: &Preprocessed,
    limits: &Limits,
    inherit_dir: bool,
) -> Result<FlowModel> {
    let directives: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (d.range.start, d.range.end))
        .collect();
    let view = SourceView::new(
        src,
        pre.body_start,
        &directives,
        SourceViewOptions {
            brace_newline: true,
            ..Default::default()
        },
    );
    let from = view.local(pre.body_start);
    let toks: Vec<Token> = FlowLexer::new(
        &view,
        from,
        true,
        FlowchartLex {
            from,
            embed_brace: None,
        },
    )
    .run();
    let db = Builder::new(builder_limits(limits, inherit_dir));
    let mut p = FlowParser::new(
        src,
        &view,
        toks,
        db,
        FlowchartParse {
            frames: Vec::new(),
            max_depth: limits.max_depth,
        },
    );
    p.header()?;
    p.document()?;
    p.db.finish().map_err(|e| p.build_error(e))?;
    let title = pre
        .front_matter
        .as_ref()
        .and_then(|f| f.title.clone())
        .filter(|t| !t.is_empty());
    let swimlane = is_swimlane(src, crate::v13::core::preprocess::diagram_start(src, pre));
    Ok(p.db.model(title, swimlane))
}
