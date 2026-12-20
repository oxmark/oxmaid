//! `shared/src/parser/flow-parser-base.ts` and `flow-parser.ts`: the flow family parser. A
//! recursive descent over the lexer's tokens following v12's `flow.jison`: vertices, links,
//! chains, the one-line statements, the header and the document loop. A dialect
//! ([`ParseDialect`]) writes its block rules, how it reads `@{ … }`, and its builder.
//!
//! Unlike the TypeScript, which reports an error and recovers to report more, the parse stops
//! at the first error: any error diagnostic fails the render, so the result is the same. The
//! probe, symbols, statement spans and the typed AST (editor features) are not ported; the AST
//! ids the model carries are (`data-ast`).

use super::kinds::{FLOW_DIRECTIONS, K};
use super::lexer::Token;
use super::model::{
    BuildError, DocItem, FlowBuilder, LabelText, LabelType, LinkInfo, VertexParts, VertexRecord,
};
use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::parser_kit::ast_ids::{node_id, AstIds};
use crate::v13::core::parser_kit::source_view::SourceView;
use crate::v13::core::pipeline::{limit_error, syntax_error};
use crate::Result;

/// A label as written: its text (as v12 read it) and how it is written (`FlowLabelNode`).
pub(crate) type Label = LabelText;

/// What a dialect gives the family's parser (`FlowParserDialect` and the abstract rules of
/// `FlowParser`).
pub(crate) trait ParseDialect: Sized {
    type B: FlowBuilder;
    /// The blanks v12's flowchart allows around `@{ … }` (`dataBlanks`).
    const DATA_BLANKS: bool;
    /// Whether `k` is one of the dialect's own statement keywords (`subgraph`).
    fn is_keyword(k: K) -> bool;
    /// v12's `destructLink`.
    fn destruct_link(end: &str, start: Option<&str>) -> LinkInfo;
    /// The dialect's own block or line whose first token has the kind `t`: whether it read one.
    fn block(p: &mut FlowParser<'_, Self>, t: K) -> Result<bool>;
    /// `end` at the cursor.
    fn close_end(p: &mut FlowParser<'_, Self>) -> Result<()>;
    /// The text ended: the blocks still open.
    fn close_open_blocks(p: &mut FlowParser<'_, Self>) -> Result<()>;
    /// A statement of the dialect's own starting with `t`, or `None`.
    fn own_statement(_p: &mut FlowParser<'_, Self>, _t: K) -> Result<Option<DocItem>> {
        Ok(None)
    }
    /// The `@{ … }` block at the cursor: its map, `None` when it is no map.
    fn shape_data(p: &mut FlowParser<'_, Self>) -> Result<Option<Map>>;
    /// Whether `k` is one of the dialect's own statement ends (agentflow's comment token).
    fn is_separator(_k: K) -> bool {
        false
    }
    /// A node mention of `name` (agentflow counts them for its AST ids).
    fn on_mention(_p: &mut FlowParser<'_, Self>, _name: &str) {}
}

/// The text of a `@{ … }` block (`FlowDataBlock`): the pieces joined, a line break inside a
/// string as `<br/>`.
pub(crate) struct DataBlock {
    pub built: String,
    pub multiline: bool,
}

/// One parse.
pub(crate) struct FlowParser<'a, D: ParseDialect> {
    pub src: &'a str,
    pub view: &'a SourceView,
    pub toks: Vec<Token>,
    pub i: usize,
    pub ids: AstIds,
    pub db: D::B,
    /// Vertices a `style` line made, by name, with that line's AST id.
    styled_only: Vec<(String, String)>,
    /// What v12's grammar collects into the innermost open block.
    pub list: Vec<DocItem>,
    pub collect: bool,
    /// The dialect's own parse state.
    pub d: D,
}

fn is_id(k: K) -> bool {
    matches!(
        k,
        K::Num
            | K::NodeString
            | K::Down
            | K::Minus
            | K::Default
            | K::Comma
            | K::Colon
            | K::Amp
            | K::Brkt
            | K::Mult
            | K::UnicodeText
    )
}

fn is_alphanum(k: K) -> bool {
    matches!(
        k,
        K::Num
            | K::UnicodeText
            | K::NodeString
            | K::Dir
            | K::Down
            | K::Minus
            | K::Comma
            | K::Colon
            | K::Amp
            | K::Brkt
            | K::Mult
    )
}

fn is_style_part(k: K) -> bool {
    matches!(
        k,
        K::Num | K::NodeString | K::Colon | K::Space | K::Brkt | K::Style
    )
}

/// The kinds of a label's run.
#[derive(Clone, Copy)]
pub(crate) enum Part {
    Text,
    Edge,
    NoTags,
    None,
}

impl<'a, D: ParseDialect> FlowParser<'a, D> {
    pub(crate) fn new(
        src: &'a str,
        view: &'a SourceView,
        toks: Vec<Token>,
        db: D::B,
        d: D,
    ) -> Self {
        FlowParser {
            src,
            view,
            toks,
            i: 0,
            ids: AstIds::default(),
            db,
            styled_only: Vec::new(),
            list: Vec::new(),
            collect: false,
            d,
        }
    }

    // ---- tokens ---------------------------------------------------------------------------

    pub(crate) fn kind_at(&self, j: usize) -> K {
        self.toks.get(j).map_or(K::End, |t| t.kind)
    }

    pub(crate) fn kind(&self) -> K {
        self.kind_at(self.i)
    }

    /// A token's text as v12 saw it.
    pub(crate) fn raw(&self, j: usize) -> String {
        match self.toks.get(j) {
            Some(t) => self.view.cook(t.start, t.end),
            None => String::new(),
        }
    }

    /// The token's source offset (for error positions).
    pub(crate) fn at(&self, j: usize) -> usize {
        match self.toks.get(j) {
            Some(t) => self.view.source(t.start),
            None => self.src.len(),
        }
    }

    fn run_text(&self, from: usize, to: usize) -> String {
        let mut s = String::new();
        for j in from..to {
            s.push_str(&self.raw(j));
        }
        s
    }

    // ---- errors -----------------------------------------------------------------------------

    /// What was found where something else was expected: the parse fails.
    pub(crate) fn fail<T>(&self, expected: &str) -> Result<T> {
        let found = match self.kind() {
            K::End | K::Eof => "the end of the text".to_string(),
            K::Newline => "a line break".to_string(),
            K::Space => "a space".to_string(),
            _ => format!("`{}`", self.raw(self.i).trim()),
        };
        Err(syntax_error(
            self.src,
            self.at(self.i),
            format!("Expected {expected}, found {found}."),
        ))
    }

    /// A builder error at the current token.
    pub(crate) fn build_error(&self, e: BuildError) -> crate::Error {
        if e.limit {
            limit_error(e.message)
        } else {
            syntax_error(
                self.src,
                self.at(self.i.min(self.toks.len().saturating_sub(1))),
                e.message,
            )
        }
    }

    /// `expect`: the token of kind `k` at the cursor, consumed.
    pub(crate) fn expect(&mut self, k: K) -> Result<usize> {
        if self.kind() != k {
            return self.fail(&format!("{k:?}"));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// `separator`: a line break, `;` or the end.
    pub(crate) fn separator(&mut self) -> Result<()> {
        if !self.line_end() {
            return self.fail("a line break or `;`");
        }
        self.i += 1;
        Ok(())
    }

    /// Whether the cursor is on a statement end (`LINE_END_SET`).
    pub(crate) fn line_end(&self) -> bool {
        let k = self.kind();
        matches!(k, K::Newline | K::Semi | K::Eof) || D::is_separator(k)
    }

    fn run(&mut self, test: fn(K) -> bool) -> Result<String> {
        if !test(self.kind()) {
            return self.fail("a node id");
        }
        let from = self.i;
        self.i += 1;
        while test(self.kind()) {
            self.i += 1;
        }
        Ok(self.run_text(from, self.i))
    }

    /// `idString`.
    pub(crate) fn id_string(&mut self) -> Result<String> {
        self.run(is_id)
    }

    /// `alphaNum`.
    pub(crate) fn alpha_num(&mut self) -> Result<String> {
        self.run(is_alphanum)
    }

    fn in_part(&self, part: Part, k: K) -> bool {
        match part {
            Part::Text => matches!(k, K::Text | K::TagStart | K::TagEnd | K::UnicodeText),
            Part::Edge => matches!(k, K::EdgeText | K::UnicodeText),
            Part::NoTags => {
                matches!(
                    k,
                    K::Num
                        | K::NodeString
                        | K::Space
                        | K::Minus
                        | K::Amp
                        | K::UnicodeText
                        | K::Colon
                        | K::Mult
                        | K::Brkt
                        | K::Style
                        | K::LinkStyle
                        | K::ClassDef
                        | K::Class
                        | K::Click
                        | K::Graph
                        | K::Dir
                        | K::EndKw
                        | K::Down
                        | K::Up
                        | K::StartLink
                ) || D::is_keyword(k)
            }
            Part::None => false,
        }
    }

    /// `labelRun`: a string or a first text token, then more text tokens of `part`.
    pub(crate) fn label_run(&mut self, part: Part, str_type: LabelType) -> Result<Label> {
        let from = self.i;
        let k = self.kind();
        let ty = if k == K::Str {
            str_type
        } else if k == K::MdStr {
            LabelType::Markdown
        } else if self.in_part(part, k) {
            LabelType::Text
        } else {
            return self.fail("label text");
        };
        self.i += 1;
        while self.in_part(part, self.kind()) {
            self.i += 1;
        }
        Ok(Label {
            text: self.run_text(from, self.i),
            ty,
        })
    }

    pub(crate) fn text(&mut self) -> Result<Label> {
        self.label_run(Part::Text, LabelType::String)
    }

    pub(crate) fn edge_text(&mut self) -> Result<Label> {
        self.label_run(Part::Edge, LabelType::String)
    }

    pub(crate) fn text_no_tags(&mut self) -> Result<Label> {
        self.label_run(Part::NoTags, LabelType::Text)
    }

    // ---- `@{ … }` ---------------------------------------------------------------------------

    /// `dataBlock`: the text of the `@{ … }` at the cursor (blocks back to back are one).
    pub(crate) fn data_block(&mut self) -> Result<DataBlock> {
        self.i += 1;
        let mut built = String::new();
        let mut in_string = false;
        loop {
            while self.kind() == K::ShapeData {
                let piece = self.raw(self.i);
                let t = self.toks[self.i];
                if piece == "\"" && t.end == t.start + 1 {
                    in_string = !in_string;
                    built.push_str(&piece);
                } else if in_string {
                    built.push_str(&br_breaks(&piece));
                } else {
                    built.push_str(&piece);
                }
                self.i += 1;
            }
            if self.kind() != K::ShapeDataEnd {
                return self.fail("`}`");
            }
            self.i += 1;
            if self.kind() != K::ShapeData {
                break;
            }
            self.i += 1;
        }
        let multiline = built.contains('\n');
        Ok(DataBlock { built, multiline })
    }

    /// `readData`: `block` read as YAML, several lines as block YAML, one line as `{ … }`.
    pub(crate) fn read_data(&self, block: &DataBlock, at: usize) -> Result<Value> {
        let text = if block.multiline {
            format!("{}\n", block.built)
        } else {
            format!("{{\n{}\n}}", block.built)
        };
        crate::v13::core::preprocess::yaml::parse_yaml(&text, 0, text.len(), "")
            .map_err(|e| syntax_error(self.src, at, e.message))
    }

    // ---- vertices and chains ------------------------------------------------------------------

    /// A vertex's AST id is its first mention's: `n:<name>`.
    pub(crate) fn node_ast(&self, name: &str) -> String {
        self.db
            .base_ref()
            .vertices
            .get(name)
            .map_or_else(|| node_id(name), |v| v.ast().to_string())
    }

    /// A node mention of `name` (its own AST id is the AST's, not the model's).
    pub(crate) fn node_mention(&mut self, name: &str) {
        if !self.styled_only.is_empty() {
            self.styled_only.retain(|(n, _)| n != name);
        }
    }

    fn add_vertex(&mut self, name: &str, parts: VertexParts) -> Result<()> {
        let ast = self.node_ast(name);
        self.db
            .add_vertex(name, &ast, parts)
            .map_err(|e| self.build_error(e))
    }

    fn vertex(&mut self) -> Result<String> {
        let name = self.id_string()?;
        self.node_mention(&name);
        D::on_mention(self, &name);
        let parts = self.shape()?;
        self.add_vertex(&name, parts)?;
        Ok(name)
    }

    fn closer(&mut self, k: K) -> Result<()> {
        self.expect(k).map(|_| ())
    }

    fn shape(&mut self) -> Result<VertexParts> {
        let k = self.kind();
        let simple = match k {
            K::Sqs => Some(("square", K::Sqe)),
            K::DoubleCircleStart => Some(("doublecircle", K::DoubleCircleEnd)),
            K::EllipseStart => Some(("ellipse", K::EllipseEnd)),
            K::StadiumStart => Some(("stadium", K::StadiumEnd)),
            K::SubroutineStart => Some(("subroutine", K::SubroutineEnd)),
            K::CylinderStart => Some(("cylinder", K::CylinderEnd)),
            K::TagEnd => Some(("odd", K::Sqe)),
            _ => None,
        };
        if let Some((ty, close)) = simple {
            self.i += 1;
            let label = self.text()?;
            self.closer(close)?;
            return Ok(VertexParts {
                label: Some(label),
                ty: Some(ty.into()),
                ..Default::default()
            });
        }
        match k {
            K::PS | K::DiamondStart => self.nested_shape(k),
            K::VertexWithPropsStart => self.props_shape(),
            K::TrapStart | K::InvTrapStart => self.trap_shape(k),
            _ => Ok(VertexParts::default()),
        }
    }

    fn nested_shape(&mut self, k: K) -> Result<VertexParts> {
        let round = k == K::PS;
        let close = if round { K::PE } else { K::DiamondStop };
        self.i += 1;
        if self.kind() != k {
            let label = self.text()?;
            self.closer(close)?;
            return Ok(VertexParts {
                label: Some(label),
                ty: Some(if round { "round" } else { "diamond" }.into()),
                ..Default::default()
            });
        }
        self.i += 1;
        let label = self.text()?;
        self.closer(close)?;
        self.closer(close)?;
        Ok(VertexParts {
            label: Some(label),
            ty: Some(if round { "circle" } else { "hexagon" }.into()),
            ..Default::default()
        })
    }

    fn props_shape(&mut self) -> Result<VertexParts> {
        self.i += 1;
        let field = self.expect(K::NodeString)?;
        let field = self.raw(field);
        self.expect(K::Colon)?;
        let value = self.expect(K::NodeString)?;
        let value = self.raw(value);
        self.expect(K::Pipe)?;
        let label = self.text()?;
        self.closer(K::Sqe)?;
        Ok(VertexParts {
            label: Some(label),
            ty: Some("rect".into()),
            props: Some((field, value)),
            ..Default::default()
        })
    }

    fn trap_shape(&mut self, k: K) -> Result<VertexParts> {
        let trap = k == K::TrapStart;
        self.i += 1;
        let label = self.text()?;
        if self.kind() != (if trap { K::InvTrapEnd } else { K::TrapEnd }) {
            self.closer(if trap { K::TrapEnd } else { K::InvTrapEnd })?;
            return Ok(VertexParts {
                label: Some(label),
                ty: Some(if trap { "trapezoid" } else { "inv_trapezoid" }.into()),
                ..Default::default()
            });
        }
        self.i += 1;
        Ok(VertexParts {
            label: Some(label),
            ty: Some(if trap { "lean_right" } else { "lean_left" }.into()),
            ..Default::default()
        })
    }

    fn styled_vertex(&mut self) -> Result<String> {
        let name = self.vertex()?;
        if self.kind() == K::StyleSeparator {
            self.i += 1;
            let cls = self.id_string()?;
            self.db.set_class(&name, &cls);
        }
        Ok(name)
    }

    /// `A`, `A@{…}`, `A & B & …`: the nodes' names.
    fn node(&mut self) -> Result<Vec<String>> {
        let mut last = self.styled_vertex()?;
        let mut nodes = vec![last.clone()];
        loop {
            if D::DATA_BLANKS && self.kind() == K::Space && self.kind_at(self.i + 1) == K::ShapeData
            {
                self.i += 1;
            }
            let data = if self.kind() == K::ShapeData {
                Some(D::shape_data(self)?)
            } else {
                None
            };
            let next = if self.kind() == K::Space && self.ampersand(data.is_some())? {
                Some(self.styled_vertex()?)
            } else {
                None
            };
            if let Some(data) = data {
                self.add_vertex(
                    &last,
                    VertexParts {
                        data: Some(data),
                        ..Default::default()
                    },
                )?;
            }
            match next {
                None => return Ok(nodes),
                Some(n) => {
                    nodes.push(n.clone());
                    last = n;
                }
            }
        }
    }

    /// The blanks at the cursor and a ` & ` after them: whether another node follows.
    fn ampersand(&mut self, after_data: bool) -> Result<bool> {
        loop {
            self.i += 1;
            if self.kind() != K::Space {
                break;
            }
        }
        if self.kind() != K::Amp {
            if after_data && !D::DATA_BLANKS {
                return self.fail("`&`");
            }
            return Ok(false);
        }
        self.i += 1;
        if self.kind() != K::Space {
            return self.fail("a space");
        }
        loop {
            self.i += 1;
            if self.kind() != K::Space {
                break;
            }
        }
        Ok(true)
    }

    fn link(&mut self) -> Result<LinkInfo> {
        let mut id = None;
        if self.kind() == K::LinkId {
            id = Some(self.raw(self.i));
            self.i += 1;
        }
        if self.kind() == K::Link {
            let mut info = D::destruct_link(&self.raw(self.i), None);
            self.i += 1;
            if id.is_some() {
                info.id = id;
            }
            if self.kind() == K::Pipe {
                self.i += 1;
                let label = self.text()?;
                info.text = Some(label);
                self.closer(K::Pipe)?;
                if self.kind() == K::Space {
                    self.i += 1;
                }
            }
            return Ok(info);
        }
        if self.kind() == K::StartLink {
            let start = self.raw(self.i);
            self.i += 1;
            let label = self.edge_text()?;
            let end = self.expect(K::Link)?;
            let end = self.raw(end);
            let mut info = D::destruct_link(&end, Some(&start));
            info.text = Some(label);
            if id.is_some() {
                info.id = id;
            }
            return Ok(info);
        }
        self.fail("a link such as `-->`")
    }

    /// Nodes joined by links. Returns what v12 collected into an enclosing block.
    fn vertex_statement(&mut self, collect: bool) -> Result<Vec<String>> {
        let first = self.node()?;
        let mut names = first.clone();
        let mut later: Vec<Vec<String>> = Vec::new();
        loop {
            if !matches!(self.kind(), K::Link | K::StartLink | K::LinkId) {
                if later.is_empty() {
                    return Ok(first);
                }
                let mut out: Vec<String> = later.into_iter().rev().flatten().collect();
                out.extend(first);
                return Ok(out);
            }
            let info = self.link()?;
            let next = self.node()?;
            let ids = &mut self.ids;
            let r = self
                .db
                .base()
                .add_link(&names, &next, &info, |a, b| ids.edge(a, b));
            r.map_err(|e| self.build_error(e))?;
            if collect {
                later.push(next.clone());
            }
            names = next;
        }
    }

    // ---- other statements -------------------------------------------------------------------

    fn style(&mut self) -> Result<String> {
        if !is_style_part(self.kind()) {
            return self.fail("a style");
        }
        let from = self.i;
        self.i += 1;
        while is_style_part(self.kind()) {
            self.i += 1;
        }
        Ok(self.run_text(from, self.i))
    }

    fn styles_opt(&mut self) -> Result<Vec<String>> {
        let mut out = vec![self.style()?];
        while self.kind() == K::Comma {
            self.i += 1;
            out.push(self.style()?);
        }
        Ok(out)
    }

    fn link_style_statement(&mut self) -> Result<()> {
        self.i += 1;
        self.expect(K::Space)?;
        let mut positions = Vec::new();
        if self.kind() == K::Default {
            positions.push(self.raw(self.i));
            self.i += 1;
        } else {
            let k = self.expect(K::Num)?;
            positions.push(self.raw(k));
            while self.kind() == K::Comma {
                self.i += 1;
                let k = self.expect(K::Num)?;
                positions.push(self.raw(k));
            }
        }
        self.expect(K::Space)?;
        if self.kind() != K::Interpolate {
            let styles = self.styles_opt()?;
            let r = self.db.base().update_link(&positions, &styles);
            return r.map_err(|e| self.build_error(e));
        }
        self.i += 1;
        self.expect(K::Space)?;
        let interpolate = self.alpha_num()?;
        let r = self
            .db
            .base()
            .update_link_interpolate(&positions, &interpolate);
        r.map_err(|e| self.build_error(e))?;
        if self.kind() == K::Space {
            self.i += 1;
            let styles = self.styles_opt()?;
            let r = self.db.base().update_link(&positions, &styles);
            r.map_err(|e| self.build_error(e))?;
        }
        Ok(())
    }

    fn expect_str(&mut self) -> Result<String> {
        if self.kind() != K::Str {
            return self.fail("a quoted string");
        }
        Ok(self.label_run(Part::None, LabelType::String)?.text)
    }

    fn click_statement(&mut self) -> Result<()> {
        let id = self.raw(self.i);
        self.i += 1;
        let k = self.kind();
        if k == K::CallbackName {
            let name = self.raw(self.i);
            self.i += 1;
            let args = if self.kind() == K::CallbackArgs {
                self.i += 1;
                Some(self.raw(self.i - 1))
            } else {
                None
            };
            return self.callback(&id, &name, args.as_deref());
        }
        let url = if k == K::Href {
            self.i += 1;
            self.expect_str()?
        } else if k == K::Str {
            self.expect_str()?
        } else {
            let name = self.alpha_num()?;
            return self.callback(&id, &name, None);
        };
        if self.kind() != K::Space {
            self.db.set_link(&id, &url, None);
            return Ok(());
        }
        self.i += 1;
        if self.kind() == K::LinkTarget {
            let target = self.raw(self.i);
            self.i += 1;
            self.db.set_link(&id, &url, Some(&target));
            return Ok(());
        }
        let tooltip = self.expect_str()?;
        if self.kind() == K::Space {
            self.i += 1;
            let t = self.expect(K::LinkTarget)?;
            let target = self.raw(t);
            self.db.set_link(&id, &url, Some(&target));
        } else {
            self.db.set_link(&id, &url, None);
        }
        self.db.base().set_tooltip(&id, &tooltip);
        Ok(())
    }

    fn callback(&mut self, id: &str, name: &str, args: Option<&str>) -> Result<()> {
        let tooltip = if self.kind() == K::Space {
            self.i += 1;
            Some(self.expect_str()?)
        } else {
            None
        };
        self.db.set_click_event(id, name, args);
        if let Some(t) = tooltip {
            self.db.base().set_tooltip(id, &t);
        }
        Ok(())
    }

    /// One statement. Returns what v12's grammar adds to an enclosing block's list.
    pub(crate) fn statement(&mut self, collect: bool) -> Result<Option<DocItem>> {
        let t = self.kind();
        match t {
            K::Style => {
                self.i += 1;
                self.expect(K::Space)?;
                let id = self.id_string()?;
                self.expect(K::Space)?;
                let styles = self.styles_opt()?;
                let known = self.db.base_ref().vertices.has(&id);
                self.add_vertex(
                    &id,
                    VertexParts {
                        styles: Some(styles),
                        ..Default::default()
                    },
                )?;
                let ast = self.ids.statement("style");
                if !known && self.db.base_ref().vertices.has(&id) {
                    match self.styled_only.iter_mut().find(|(n, _)| *n == id) {
                        Some(e) => e.1 = ast,
                        None => self.styled_only.push((id, ast)),
                    }
                }
                self.separator()?;
                Ok(None)
            }
            K::LinkStyle => {
                self.link_style_statement()?;
                self.ids.statement("linkStyle");
                self.separator()?;
                Ok(None)
            }
            K::ClassDef => {
                self.i += 1;
                self.expect(K::Space)?;
                let id = self.id_string()?;
                self.expect(K::Space)?;
                let styles = self.styles_opt()?;
                self.db.base().add_class(&id, &styles);
                self.ids.statement("classDef");
                self.separator()?;
                Ok(None)
            }
            K::Class => {
                self.i += 1;
                self.expect(K::Space)?;
                let targets = self.id_string()?;
                self.expect(K::Space)?;
                let cls = self.id_string()?;
                self.db.set_class(&targets, &cls);
                self.ids.statement("class");
                self.separator()?;
                Ok(None)
            }
            K::Click => {
                self.click_statement()?;
                self.ids.statement("click");
                self.separator()?;
                Ok(None)
            }
            K::DirectionTB | K::DirectionBT | K::DirectionRL | K::DirectionLR | K::DirectionTD => {
                self.i += 1;
                self.ids.statement("direction");
                let k = [
                    K::DirectionTB,
                    K::DirectionBT,
                    K::DirectionRL,
                    K::DirectionLR,
                    K::DirectionTD,
                ]
                .iter()
                .position(|&d| d == t)
                .unwrap_or(0);
                Ok(Some(DocItem::Dir(FLOW_DIRECTIONS[k].to_string())))
            }
            _ if is_id(t) => self.chain(collect).map(|n| Some(DocItem::List(n))),
            _ => {
                if let Some(v) = self.acc_statement(t)? {
                    return Ok(Some(DocItem::Str(v)));
                }
                if let Some(item) = D::own_statement(self, t)? {
                    return Ok(Some(item));
                }
                self.fail("a statement")
            }
        }
    }

    fn acc_statement(&mut self, t: K) -> Result<Option<String>> {
        let value;
        match t {
            K::AccTitle => {
                self.i += 1;
                let k = self.expect(K::AccTitleValue)?;
                value = crate::v13::core::svg::style::js_trim(&self.raw(k)).to_string();
                self.db.base().set_acc_title(&value);
                self.ids.statement("accTitle");
            }
            K::AccDescr => {
                self.i += 1;
                let k = self.expect(K::AccDescrValue)?;
                value = crate::v13::core::svg::style::js_trim(&self.raw(k)).to_string();
                self.db.base().set_acc_description(&value);
                self.ids.statement("accDescr");
            }
            K::AccDescrMultilineValue => {
                value = crate::v13::core::svg::style::js_trim(&self.raw(self.i)).to_string();
                self.i += 1;
                self.db.base().set_acc_description(&value);
                self.ids.statement("accDescr");
            }
            _ => return Ok(None),
        }
        Ok(Some(value))
    }

    fn chain(&mut self, collect: bool) -> Result<Vec<String>> {
        let nodes = self.vertex_statement(collect)?;
        self.ids.statement("chain");
        self.separator()?;
        Ok(nodes)
    }

    // ---- the document and the header ----------------------------------------------------------

    /// The statements to the end of the text.
    pub(crate) fn document(&mut self) -> Result<()> {
        loop {
            let t = self.kind();
            if t == K::End {
                break;
            }
            self.document_item(t)?;
        }
        D::close_open_blocks(self)?;
        let styled = std::mem::take(&mut self.styled_only);
        for (name, ast) in styled {
            if let Some(v) = self.db.base().vertices.get_mut(&name) {
                v.set_ast(ast);
            }
        }
        Ok(())
    }

    fn document_item(&mut self, t: K) -> Result<()> {
        if t == K::EndKw {
            return D::close_end(self);
        }
        if matches!(t, K::Semi | K::Newline | K::Space | K::Eof) {
            if self.collect {
                let raw = self.raw(self.i);
                self.list.push(DocItem::Str(raw));
            }
            self.i += 1;
            return Ok(());
        }
        if D::block(self, t)? {
            return Ok(());
        }
        let collect = self.collect;
        let item = self.statement(collect)?;
        if collect {
            match item {
                Some(DocItem::List(l)) if l.is_empty() => {}
                Some(item) => self.list.push(item),
                None => {}
            }
        }
        Ok(())
    }

    /// The header: blanks, the keyword and a direction.
    pub(crate) fn header(&mut self) -> Result<()> {
        while matches!(self.kind(), K::Space | K::Newline) || D::is_separator(self.kind()) {
            self.i += 1;
        }
        if self.kind() != K::Graph {
            return self.fail("`graph` or `flowchart`");
        }
        self.i += 1;
        if self.kind() == K::NoDir {
            self.i += 1;
            self.db.base().set_direction("TB");
            self.ids.statement("header");
            return Ok(());
        }
        if self.kind() == K::Error {
            return self.fail("a direction such as `TD` or `LR`");
        }
        let k = self.expect(K::Dir)?;
        let dir = self.raw(k);
        let t = self.kind();
        if t == K::Space {
            loop {
                self.i += 1;
                if self.kind() != K::Space {
                    break;
                }
            }
            if self.kind() != K::Newline {
                return self.fail("a line break");
            }
        } else if !matches!(t, K::Semi | K::Newline) && !D::is_separator(t) {
            return self.fail("a line break or `;`");
        }
        self.i += 1;
        self.db.base().set_direction(&dir);
        self.ids.statement("header");
        Ok(())
    }
}

/// `/\n\s*/g` → `<br/>`.
fn br_breaks(piece: &str) -> String {
    if !piece.contains('\n') {
        return piece.to_string();
    }
    let mut out = String::with_capacity(piece.len() + 8);
    let mut it = piece.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\n' {
            out.push_str("<br/>");
            while it
                .peek()
                .is_some_and(|&d| crate::v13::core::parser_kit::source_view::is_space_char(d))
            {
                it.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether the value is a YAML mapping (`isYamlMap`).
pub(crate) fn yaml_map(v: Value) -> Option<Map> {
    match v {
        Value::Obj(m) => Some(m),
        _ => None,
    }
}

/// The value of a YAML mapping key, by JavaScript truthiness.
pub(crate) fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(Value::truthy)
}

/// The flow family's parse limits (`flowBuilderLimits`).
pub(crate) fn builder_limits(
    limits: &crate::v13::core::pipeline::Limits,
    inherit_dir: bool,
) -> super::model::BuilderLimits {
    super::model::BuilderLimits {
        max_edges: limits.max_edges,
        max_nodes: limits.max_nodes,
        inherit_dir,
    }
}

#[allow(unused_imports)]
use VertexRecord as _;
