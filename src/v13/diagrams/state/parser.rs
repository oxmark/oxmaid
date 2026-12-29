//! The state parser and model builder: `src/parser/parser.ts` (v12's `stateDiagram.jison`
//! grammar, one rule per method), `src/parser/cursor.ts`, `src/parser/regions.ts`,
//! `src/parser/names.ts`, `src/parser/tables.ts` and the `StateBuilder` of
//! `src/parser/model.ts` (v12's `StateDB`: `docTranslator`, `extract`, `dataFetcher`).
//!
//! Mermaid 13 reports every error and recovers; any error rejects the render, so this parser
//! stops at the first one. Warnings are dropped. Only the AST ids the drawing carries are handed
//! out (`n:`, `e:`, `s:`, `r:`, `note:`), in the TS call order.

use std::collections::HashMap;

use super::lexer::{lex, Tok, K};
use super::{
    StateClass, StateKind, StateLink, StateModel, StateNode, StateNote, StateRegion,
    StateTransition,
};
use crate::source::Prepared;
use crate::v13::core::embed::EmbeddedBlock;
use crate::v13::core::layout::types::Dir;
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::js_trim;
use crate::v13::diagrams::chart_kit::decode_placeholders;
use crate::v13::diagrams::graph_common::{esc_id, AstIds};
use crate::v13::shared::parser::fold::fold_view;
use crate::{Error, Result};

/// A description as v12's statements carry it: none, a string, or several lines.
#[derive(Debug, Clone)]
enum Desc {
    None,
    One(String),
    Many(Vec<String>),
}

impl Desc {
    /// JavaScript truthiness.
    fn truthy(&self) -> bool {
        match self {
            Desc::None => false,
            Desc::One(s) => !s.is_empty(),
            Desc::Many(_) => true,
        }
    }

    /// `[d].flat()`.
    fn flat(&self) -> Vec<String> {
        match self {
            Desc::None => Vec::new(),
            Desc::One(s) => vec![s.clone()],
            Desc::Many(v) => v.clone(),
        }
    }
}

/// v12's state types; `Note` is the `undefined` a note statement carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemType {
    Default,
    Fork,
    Join,
    Choice,
    Divider,
    Note,
}

#[derive(Debug, Clone)]
struct NoteRef {
    position: String,
    text: String,
    ast: String,
}

/// `StateItem`.
#[derive(Debug, Clone)]
struct StateItem {
    id: String,
    ty: ItemType,
    description: Desc,
    markdown: bool,
    doc: Option<Vec<Item>>,
    note: Option<NoteRef>,
    classes: Option<Vec<String>>,
    start: Option<bool>,
    ast: String,
    region: Option<usize>,
    tail: Option<(String, usize)>,
    /// An embedded diagram block's title, empty when it has none.
    embed: Option<String>,
}

impl StateItem {
    fn new(id: String, ty: ItemType, description: Desc, ast: String) -> Self {
        StateItem {
            id,
            ty,
            description,
            markdown: false,
            doc: None,
            note: None,
            classes: None,
            start: None,
            ast,
            region: None,
            tail: None,
            embed: None,
        }
    }
}

/// `Item`: v12's statement tree.
#[derive(Debug, Clone)]
enum Item {
    State(Box<StateItem>),
    Relation {
        state1: Box<StateItem>,
        state2: Box<StateItem>,
        description: Option<String>,
        ast: String,
    },
    ClassDef {
        id: String,
        classes: String,
    },
    Style {
        id: String,
        style_class: String,
    },
    ApplyClass {
        id: String,
        style_class: String,
    },
    Dir(Dir),
    Click {
        id: String,
        url: String,
        tooltip: String,
    },
    Noop,
}

/// The composite state a document is the body of.
struct Scope {
    name: String,
    depth: usize,
}

/// `keyOf`: the name a mention's AST id is built from; `[*]` is scoped to its composite.
fn key_of(name: &str, scope: Option<&Scope>, end: bool) -> String {
    if name != "[*]" {
        return name.to_string();
    }
    let at = scope.map_or(String::new(), |s| format!("{}/", s.name));
    format!("{at}[*]{}", if end { "end" } else { "start" })
}

/// `trimColon`.
fn trim_colon(s: &str) -> String {
    match s.strip_prefix(':') {
        Some(rest) => js_trim(rest).to_string(),
        None => js_trim(s).to_string(),
    }
}

/// `RE_MARKDOWN_STRING` on the trimmed description: one pair of backticks around it.
fn markdown_string(descr: &str) -> bool {
    let t = js_trim(descr);
    t.len() >= 2 && t.starts_with('`') && t.ends_with('`') && !t[1..t.len() - 1].contains('`')
}

struct Parser<'a> {
    src: &'a str,
    text: &'a [char],
    origin: Vec<usize>,
    toks: Vec<Tok>,
    i: usize,
    ids: AstIds,
    region_count: HashMap<String, usize>,
    dividers: usize,
    limits: &'a Limits,
    acc_title: String,
    acc_descr: String,
    embeds: Vec<EmbeddedBlock>,
    /// The ids of `id@{ view: collapsed }`, and where each is.
    folds: Vec<(String, usize)>,
}

type R<T> = std::result::Result<T, Error>;

impl Parser<'_> {
    fn kind(&self) -> K {
        self.toks.get(self.i).map_or(K::Eof, |t| t.kind)
    }

    /// A token's image as v12's lexer gave it, entities read as v12's renderer read them.
    fn text(&self, j: usize) -> String {
        let Some(t) = self.toks.get(j) else {
            return String::new();
        };
        let last = self.text.len().saturating_sub(1);
        let b = t.b.min(last);
        let a = t.a.min(b);
        let s: String = self.text[a..b].iter().collect();
        decode_placeholders(&s)
    }

    fn source_at(&self, j: usize) -> usize {
        self.toks
            .get(j)
            .and_then(|t| self.origin.get(t.a).copied())
            .unwrap_or(self.src.len())
    }

    fn fail(&self) -> Error {
        let found = match self.kind() {
            K::Eof | K::EndOfInput => "the end of the text".to_string(),
            K::Newline => "a line break".to_string(),
            _ => format!("`{}`", js_trim(&self.text(self.i))),
        };
        syntax_error(
            self.src,
            self.source_at(self.i),
            format!("Unexpected {found} in the state diagram."),
        )
    }

    fn expect(&mut self, want: &[K]) -> R<usize> {
        if !want.contains(&self.kind()) {
            return Err(self.fail());
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn header(&mut self) -> R<()> {
        while matches!(self.kind(), K::Newline | K::EndOfInput) {
            self.i += 1;
        }
        if self.kind() != K::Sd {
            return Err(self.fail());
        }
        self.i += 1;
        Ok(())
    }

    /// `document`: statements and line breaks, to the end (or the `}` of `scope`).
    fn document(&mut self, scope: Option<&Scope>, doc: &mut Vec<Item>) -> R<()> {
        loop {
            match self.kind() {
                K::Newline | K::EndOfInput => self.i += 1,
                K::Eof => return Ok(()),
                K::StructStop if scope.is_some() => return Ok(()),
                _ => self.statement(scope, doc)?,
            }
        }
    }

    fn statement(&mut self, scope: Option<&Scope>, doc: &mut Vec<Item>) -> R<()> {
        let from = self.i;
        match self.kind() {
            K::Id | K::EdgeState => self.state_or_transition(scope, doc),
            K::ClassDef => {
                self.i += 1;
                if self.kind() == K::DefaultClassDefId {
                    return Err(syntax_error(
                        self.src,
                        self.source_at(self.i),
                        "`classDef default` is not supported in state diagrams: give the class another name and apply it with `class`.",
                    ));
                }
                let j = self.expect(&[K::ClassDefId])?;
                let id = js_trim(&self.text(j)).to_string();
                let j = self.expect(&[K::ClassDefStyleOpts])?;
                let classes = js_trim(&self.text(j)).to_string();
                doc.push(Item::ClassDef { id, classes });
                Ok(())
            }
            K::Style => {
                self.i += 1;
                let j = self.expect(&[K::StyleIds])?;
                let id = js_trim(&self.text(j)).to_string();
                let j = self.expect(&[K::StyleDefStyleOpts])?;
                let style_class = js_trim(&self.text(j)).to_string();
                doc.push(Item::Style { id, style_class });
                Ok(())
            }
            K::Class => {
                self.i += 1;
                let j = self.expect(&[K::ClassEntityIds])?;
                let id = js_trim(&self.text(j)).to_string();
                let j = self.expect(&[K::StyleClass])?;
                let style_class = js_trim(&self.text(j)).to_string();
                doc.push(Item::ApplyClass { id, style_class });
                Ok(())
            }
            K::CompositeState => {
                self.i += 1;
                let name = js_trim(&self.text(from)).to_string();
                if self.kind() == K::StructStart {
                    return self.composite(scope, doc, name, None);
                }
                // `state X` alone: jison's action returns the name, which v12 then ignores.
                self.ids.node(&key_of(&name, scope, false));
                doc.push(Item::Noop);
                Ok(())
            }
            K::StateDescr => self.described_state(scope, doc),
            K::MultiWordState => Err(syntax_error(
                self.src,
                self.source_at(self.i),
                "A state name must be a single word.",
            )),
            K::Click => self.click(doc),
            K::Embed => self.embed(doc),
            K::Fork | K::Join | K::Choice => {
                let ty = match self.kind() {
                    K::Fork => ItemType::Fork,
                    K::Join => ItemType::Join,
                    _ => ItemType::Choice,
                };
                self.i += 1;
                let raw = self.text(from);
                let ast = self.ids.node(&key_of(js_trim(&raw), scope, false));
                doc.push(Item::State(Box::new(StateItem::new(
                    raw,
                    ty,
                    Desc::None,
                    ast,
                ))));
                Ok(())
            }
            K::Concurrent => {
                self.i += 1;
                self.dividers += 1;
                let id = format!("divider-id-{}", self.dividers);
                doc.push(Item::State(Box::new(StateItem::new(
                    id,
                    ItemType::Divider,
                    Desc::None,
                    String::new(),
                ))));
                Ok(())
            }
            K::Note => self.note(scope, doc),
            K::DirectionTB | K::DirectionBT | K::DirectionRL | K::DirectionLR => {
                let d = match self.kind() {
                    K::DirectionTB => Dir::TB,
                    K::DirectionBT => Dir::BT,
                    K::DirectionRL => Dir::RL,
                    _ => Dir::LR,
                };
                self.i += 1;
                doc.push(Item::Dir(d));
                Ok(())
            }
            K::AccTitle => {
                self.i += 1;
                let j = self.expect(&[K::AccTitleValue])?;
                self.acc_title = js_trim(&self.text(j)).trim_start().to_string();
                doc.push(Item::Noop);
                Ok(())
            }
            K::AccDescr => {
                self.i += 1;
                let j = self.expect(&[K::AccDescrValue])?;
                self.acc_descr = acc_descr(js_trim(&self.text(j)));
                doc.push(Item::Noop);
                Ok(())
            }
            K::AccDescrMultilineValue => {
                self.i += 1;
                self.acc_descr = acc_descr(js_trim(&self.text(from)));
                doc.push(Item::Noop);
                Ok(())
            }
            K::HideEmpty => {
                self.i += 1;
                doc.push(Item::Noop);
                Ok(())
            }
            K::Scale => {
                self.i += 1;
                self.expect(&[K::Width])?;
                doc.push(Item::Noop);
                Ok(())
            }
            _ => Err(self.fail()),
        }
    }

    /// `idStatement`: `A`, `[*]`, `A:::cls`.
    fn id_statement(&mut self, scope: Option<&Scope>, end: bool) -> R<(StateItem, String)> {
        let j = self.expect(&[K::Id, K::EdgeState])?;
        let name = js_trim(&self.text(j)).to_string();
        let ast = self.ids.node(&key_of(&name, scope, end));
        let mut item = StateItem::new(
            name.clone(),
            ItemType::Default,
            Desc::One(String::new()),
            ast,
        );
        if self.kind() == K::StyleSeparator {
            self.i += 1;
            let c = self.expect(&[K::Id])?;
            item.classes = Some(vec![js_trim(&self.text(c)).to_string()]);
        }
        Ok((item, name))
    }

    fn state_or_transition(&mut self, scope: Option<&Scope>, doc: &mut Vec<Item>) -> R<()> {
        let (mut item, name) = self.id_statement(scope, false)?;
        match self.kind() {
            K::EmbedFold => return self.fold(name),
            K::Descr => {
                item.description = Desc::One(trim_colon(&self.text(self.i)));
                self.i += 1;
                doc.push(Item::State(Box::new(item)));
                return Ok(());
            }
            K::Arrow => {}
            _ => {
                doc.push(Item::State(Box::new(item)));
                return Ok(());
            }
        }
        self.i += 1;
        let (item2, name2) = self.id_statement(scope, true)?;
        let ast = self
            .ids
            .edge(&key_of(&name, scope, false), &key_of(&name2, scope, true));
        let mut description = None;
        if self.kind() == K::Descr {
            description = Some(trim_colon(&self.text(self.i)));
            self.i += 1;
        }
        doc.push(Item::Relation {
            state1: Box::new(item),
            state2: Box::new(item2),
            description,
            ast,
        });
        Ok(())
    }

    /// `mermaid id["Title"] {` body `}`: a state with the block's id, and the block. The body is
    /// one token, which the host never reads.
    fn embed(&mut self, doc: &mut Vec<Item>) -> R<()> {
        let from = self.i;
        self.i += 1;
        let j = self.expect(&[K::EmbedId])?;
        let name = js_trim(&self.text(j)).to_string();
        let mut title = String::new();
        if self.kind() == K::EmbedTitle {
            let text = self.text(self.i);
            self.i += 1;
            let inner = js_trim(text.get(1..text.len().saturating_sub(1)).unwrap_or(""));
            // `/^"(.*)"$/s`
            title = inner
                .strip_prefix('"')
                .and_then(|t| t.strip_suffix('"'))
                .unwrap_or(inner)
                .to_string();
        }
        self.expect(&[K::EmbedOpen])?;
        let body = self.expect(&[K::EmbedBody])?;
        if self.kind() != K::EmbedEnd {
            return Err(syntax_error(
                self.src,
                self.source_at(from),
                format!("Unclosed block: the `mermaid {name}` block has no closing `}}`. Add `}}` on its own line to close it."),
            ));
        }
        self.i += 1;
        // The body as written, the comment lines at its ends included: from the line after the
        // opener to its closing line.
        let source = |i: usize| self.origin.get(i).copied().unwrap_or(self.src.len());
        let start = source(self.toks[body].a.saturating_sub(1));
        let start = start
            + match self.src.as_bytes().get(start..) {
                Some([b'\r', b'\n', ..]) => 2,
                Some([_, ..]) => 1,
                _ => 0,
            };
        let end = source(self.toks[body].b);
        let ast = self.ids.node(&name);
        let mut item = StateItem::new(
            name.clone(),
            ItemType::Default,
            Desc::One(String::new()),
            ast,
        );
        item.embed = Some(title);
        doc.push(Item::State(Box::new(item)));
        self.embeds.push(EmbeddedBlock {
            id: name,
            start,
            end: end.max(start),
            folded: false,
        });
        Ok(())
    }

    /// `id@{ view: collapsed }`: folds block `id`, checked once all is read (`foldData`).
    fn fold(&mut self, name: String) -> R<()> {
        let at = self.source_at(self.i);
        let data = self.text(self.i);
        self.i += 1;
        if !data.ends_with('}') {
            let message = "Unclosed `@{`: add `}` at the end of the line to close it.";
            return Err(syntax_error(self.src, at, message));
        }
        if fold_view(&data) != Some(true) {
            let message = "`@{ … }` in a state diagram takes only `view: collapsed`, which folds a `mermaid` block.";
            return Err(syntax_error(self.src, at, message));
        }
        self.folds.push((name, at));
        Ok(())
    }

    /// `applyFolds`: a fold whose id is not a block is an error.
    fn apply_folds(&mut self) -> R<()> {
        let index: HashMap<String, usize> = self
            .embeds
            .iter()
            .enumerate()
            .rev()
            .map(|(i, b)| (b.id.clone(), i))
            .collect();
        for (id, at) in &self.folds {
            let Some(&i) = index.get(id) else {
                return Err(syntax_error(
                    self.src,
                    *at,
                    format!("`@{{ view: collapsed }}` folds a `mermaid` block, and `{id}` is not one. Folding other states is not supported."),
                ));
            };
            self.embeds[i].folded = true;
        }
        Ok(())
    }

    /// `state "…" as X`, optionally with a body.
    fn described_state(&mut self, scope: Option<&Scope>, doc: &mut Vec<Item>) -> R<()> {
        let from = self.i;
        self.i += 1;
        let descr = self.text(from);
        self.expect(&[K::As])?;
        let j = self.expect(&[K::Id])?;
        let raw = self.text(j);
        if self.kind() == K::StructStart {
            return self.composite(scope, doc, js_trim(&raw).to_string(), Some(descr));
        }
        let mut id = raw.clone();
        let mut description = Desc::One(js_trim(&descr).to_string());
        if raw.contains(':') {
            let mut parts = raw.split(':');
            id = parts.next().unwrap_or("").to_string();
            let second = parts.next().unwrap_or("").to_string();
            description = Desc::Many(vec![js_trim(&descr).to_string(), second]);
        }
        let ast = self.ids.node(&key_of(js_trim(&id), scope, false));
        let mut item = StateItem::new(id, ItemType::Default, description, ast);
        item.markdown = markdown_string(&descr);
        doc.push(Item::State(Box::new(item)));
        Ok(())
    }

    /// `… { document }`: the `{` is the current token.
    fn composite(
        &mut self,
        scope: Option<&Scope>,
        doc: &mut Vec<Item>,
        name: String,
        descr: Option<String>,
    ) -> R<()> {
        let open = self.i;
        self.i += 1;
        let depth = scope.map_or(0, |s| s.depth) + 1;
        let ast = self.ids.subgraph(&name);
        let mut body = Vec::new();
        let max = self.limits.max_depth;
        if depth > max {
            return Err(limit_error(format!(
                "Composite states are nested {depth} deep here, over the limit of {max}. The limit is set by the page or app that renders the diagram."
            )));
        }
        let inner = Scope {
            name: name.clone(),
            depth,
        };
        self.document(Some(&inner), &mut body)?;
        if self.kind() == K::StructStop {
            self.i += 1;
        } else {
            return Err(syntax_error(
                self.src,
                self.source_at(open),
                format!("Unclosed composite state: the `{{` of `{name}` has no closing `}}`."),
            ));
        }
        let tail = self.split_regions(&name, &mut body);
        let markdown = descr.as_deref().is_some_and(markdown_string);
        let mut item = StateItem::new(
            name,
            ItemType::Default,
            Desc::One(descr.unwrap_or_default()),
            ast,
        );
        item.doc = Some(body);
        item.markdown = markdown;
        item.tail = tail;
        doc.push(Item::State(Box::new(item)));
        Ok(())
    }

    /// `splitRegions`: each `--` of composite `name` takes the AST id and ordinal of the region
    /// it closes; returns the last region's, when `--` splits the composite.
    fn split_regions(&mut self, name: &str, items: &mut [Item]) -> Option<(String, usize)> {
        let is_divider = |it: &Item| matches!(it, Item::State(s) if s.ty == ItemType::Divider);
        let last = items.iter().rposition(is_divider)?;
        if last == items.len() - 1 {
            return None;
        }
        let key = esc_id(name).into_owned();
        let mut k = self.region_count.get(name).copied().unwrap_or(0);
        for it in items.iter_mut() {
            if let Item::State(s) = it {
                if s.ty == ItemType::Divider {
                    k += 1;
                    s.ast = format!("r:{key}#{k}");
                    s.region = Some(k);
                }
            }
        }
        k += 1;
        self.region_count.insert(name.to_string(), k);
        Some((format!("r:{key}#{k}"), k))
    }

    /// `note left of A : …`, `note right of A … end note`, `note "…" as N`.
    fn note(&mut self, scope: Option<&Scope>, doc: &mut Vec<Item>) -> R<()> {
        self.i += 1;
        let k = self.kind();
        if k == K::NoteText {
            // A floating note: jison's grammar accepts it and v12 draws nothing.
            self.i += 1;
            self.expect(&[K::As])?;
            self.expect(&[K::Id])?;
            self.ids.statement("note");
            doc.push(Item::Noop);
            return Ok(());
        }
        if k != K::LeftOf && k != K::RightOf {
            return Err(self.fail());
        }
        let position = js_trim(&self.text(self.i)).to_string();
        self.i += 1;
        let j = self.expect(&[K::Id])?;
        let target = js_trim(&self.text(j)).to_string();
        if self.kind() == K::Error {
            return Err(syntax_error(
                self.src,
                self.source_at(j),
                format!("Unclosed note: the note on `{target}` has no text."),
            ));
        }
        let t = self.expect(&[K::NoteText])?;
        let text = js_trim(&self.text(t)).to_string();
        let note_ast = self.ids.statement("note");
        let ast = self.ids.node(&key_of(&target, scope, false));
        let mut item = StateItem::new(target, ItemType::Note, Desc::None, ast);
        item.note = Some(NoteRef {
            position,
            text,
            ast: note_ast,
        });
        doc.push(Item::State(Box::new(item)));
        Ok(())
    }

    /// `click A "url" "tooltip"` / `click A href "url"`, then a line break.
    fn click(&mut self, doc: &mut Vec<Item>) -> R<()> {
        self.i += 1;
        let j = self.expect(&[K::Id, K::EdgeState])?;
        let id = js_trim(&self.text(j)).to_string();
        let url;
        let mut tooltip = String::new();
        if self.kind() == K::Href {
            self.i += 1;
            let s = self.expect(&[K::String])?;
            url = self.text(s);
        } else {
            let s = self.expect(&[K::String])?;
            url = self.text(s);
            let s = self.expect(&[K::String])?;
            tooltip = self.text(s);
        }
        self.expect(&[K::Newline, K::EndOfInput])?;
        doc.push(Item::Click { id, url, tooltip });
        Ok(())
    }
}

/// `setAccDescr`: `text.replace(/\n\s+/g, '\n')`.
fn acc_descr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        out.push(c);
        if c == '\n' {
            while it
                .peek()
                .is_some_and(|&c| crate::v13::core::preprocess::is_space(c))
            {
                it.next();
            }
        }
    }
    out
}

// ---- building (`StateBuilder`) ----------------------------------------------------------

/// v12's node shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    None,
    Rect,
    Start,
    End,
    Fork,
    Join,
    Choice,
    Divider,
    WithDesc,
    Group,
}

#[derive(Debug, Clone)]
enum NodeDesc {
    Str(String),
    Arr(Vec<String>),
}

/// v12's `nodeDb` record of one id.
struct GraphNode {
    id: String,
    ast: String,
    shape: Shape,
    description: NodeDesc,
    markdown: Vec<usize>,
    is_group: bool,
    region: bool,
    dir: Option<Dir>,
    parent: Option<String>,
    classes: Vec<String>,
    styles: Vec<String>,
    /// The title of the block the state is.
    embed: Option<String>,
    /// Whether a mention gave it a description or statements.
    content: bool,
}

#[derive(Default)]
struct TableEntry {
    classes: Vec<String>,
    styles: Vec<String>,
}

struct Builder<'a> {
    src: &'a str,
    limits: &'a Limits,
    table: HashMap<String, TableEntry>,
    classes: Vec<StateClass>,
    class_index: HashMap<String, usize>,
    links: Vec<StateLink>,
    records: Vec<GraphNode>,
    record_index: HashMap<String, usize>,
    /// Records drawn, in creation order.
    nodes: Vec<usize>,
    regions: Vec<StateRegion>,
    transitions: Vec<StateTransition>,
    notes: Vec<StateNote>,
    edge_count: usize,
    states: usize,
}

/// `getDir`: the last `direction` among the statements.
fn dir_of(doc: Option<&Vec<Item>>) -> Option<Dir> {
    let mut dir = None;
    for item in doc.into_iter().flatten() {
        if let Item::Dir(d) = item {
            dir = Some(*d);
        }
    }
    dir
}

/// `s` without the `"` runs at its ends.
fn unquote(s: &str) -> String {
    s.trim_matches('"').to_string()
}

impl Builder<'_> {
    /// v12 `docTranslator`.
    fn translate(&mut self, scope: &str, item: &mut Item, first: bool) {
        match item {
            Item::Relation { state1, state2, .. } => {
                self.translate_state(scope, state1, true);
                self.translate_state(scope, state2, false);
            }
            Item::State(s) => self.translate_state(scope, s, first),
            _ => {}
        }
    }

    fn translate_state(&mut self, scope: &str, item: &mut StateItem, first: bool) {
        if item.id == "[*]" {
            item.id = format!("{scope}{}", if first { "_start" } else { "_end" });
            item.start = Some(first);
        } else {
            item.id = js_trim(&item.id).to_string();
        }
        let Some(doc) = item.doc.take() else {
            return;
        };
        let mut regions: Vec<StateItem> = Vec::new();
        let mut current: Vec<Item> = Vec::new();
        for stmt in doc {
            match stmt {
                Item::State(mut s) if s.ty == ItemType::Divider => {
                    s.doc = Some(std::mem::take(&mut current));
                    regions.push(*s);
                }
                other => current.push(other),
            }
        }
        let mut doc: Vec<Item> = if !regions.is_empty() && !current.is_empty() {
            let last = regions.last().expect("a region");
            let mut tail = last.clone();
            tail.doc = Some(current);
            tail.ast = item
                .tail
                .as_ref()
                .map_or_else(|| last.ast.clone(), |t| t.0.clone());
            tail.region = Some(item.tail.as_ref().map_or(regions.len() + 1, |t| t.1));
            regions.push(tail);
            for (k, r) in regions.iter_mut().enumerate() {
                r.id = format!("{}:region{}", item.id, r.region.unwrap_or(k + 1));
            }
            regions
                .into_iter()
                .map(|r| Item::State(Box::new(r)))
                .collect()
        } else if !regions.is_empty() {
            // v12 splits nothing when the last region is empty: the `--` are dropped.
            let mut all = Vec::new();
            for r in regions {
                all.extend(r.doc.unwrap_or_default());
            }
            all.extend(current);
            all
        } else {
            current
        };
        let id = item.id.clone();
        for stmt in &mut doc {
            self.translate(&id, stmt, true);
        }
        item.doc = Some(doc);
    }

    /// v12 `addState`, for the state table.
    fn add_state(&mut self, id: &str, classes: Option<&Vec<String>>) -> String {
        let key = js_trim(id).to_string();
        self.table.entry(key.clone()).or_default();
        for c in classes.into_iter().flatten() {
            self.set_css_class(&key, js_trim(c));
        }
        key
    }

    /// v12 `setCssClass`.
    fn set_css_class(&mut self, ids: &str, cls: &str) {
        for id in ids.split(',') {
            let key = if self.table.contains_key(id) {
                id.to_string()
            } else {
                self.add_state(id, None)
            };
            if let Some(e) = self.table.get_mut(&key) {
                e.classes.push(cls.to_string());
            }
        }
    }

    /// v12 `extract`: the top-level statements fill the state table, classes and links.
    fn extract(&mut self, root: &[Item]) {
        for item in root {
            match item {
                Item::State(s) => {
                    self.add_state(&s.id, None);
                }
                Item::Relation { state1, state2, .. } => {
                    self.add_state(&state1.id, state1.classes.as_ref());
                    self.add_state(&state2.id, state2.classes.as_ref());
                }
                Item::ClassDef { id, classes } => self.add_style_class(js_trim(id), classes),
                Item::Style { id, style_class } => {
                    let styles: Vec<String> = style_class
                        .split(',')
                        .map(|x| js_trim(&x.replace(';', "")).to_string())
                        .collect();
                    for id in js_trim(id).split(',') {
                        let key = if self.table.contains_key(id) {
                            id.to_string()
                        } else {
                            self.add_state(id, None)
                        };
                        if let Some(e) = self.table.get_mut(&key) {
                            e.styles = styles.clone();
                        }
                    }
                }
                Item::ApplyClass { id, style_class } => {
                    self.set_css_class(js_trim(id), style_class);
                }
                Item::Click { id, url, tooltip } => self.links.push(StateLink {
                    id: id.clone(),
                    url: unquote(url),
                    tooltip: unquote(tooltip),
                }),
                Item::Dir(_) | Item::Noop => {}
            }
        }
    }

    /// v12 `addStyleClass`.
    fn add_style_class(&mut self, id: &str, attributes: &str) {
        let k = match self.class_index.get(id) {
            Some(&k) => k,
            None => {
                self.classes.push(StateClass {
                    id: id.to_string(),
                    styles: Vec::new(),
                });
                self.class_index
                    .insert(id.to_string(), self.classes.len() - 1);
                self.classes.len() - 1
            }
        };
        if attributes.is_empty() {
            return;
        }
        for attrib in attributes.split(',') {
            // `attrib.replace(/([^;]*);/, '$1')`: the first `;` goes.
            let fixed = match attrib.find(';') {
                Some(at) => format!("{}{}", &attrib[..at], &attrib[at + 1..]),
                None => attrib.to_string(),
            };
            self.classes[k].styles.push(js_trim(&fixed).to_string());
        }
    }

    /// v12 `dataFetcher`: the walk that makes the graph.
    fn fetch(&mut self, item: &StateItem, parent: Option<&str>) -> R<()> {
        if item.id != "root" {
            self.node(item, parent)?;
        }
        for stmt in item.doc.iter().flatten() {
            match stmt {
                Item::State(s) => self.fetch(s, Some(&item.id))?,
                Item::Relation {
                    state1,
                    state2,
                    description,
                    ast,
                } => {
                    self.fetch(state1, Some(&item.id))?;
                    self.fetch(state2, Some(&item.id))?;
                    self.transitions.push(StateTransition {
                        id: format!("edge{}", self.edge_count),
                        ast: ast.clone(),
                        from: state1.id.clone(),
                        to: state2.id.clone(),
                        label: description.clone().unwrap_or_default(),
                    });
                    self.edge_count += 1;
                    let max = self.limits.max_edges;
                    if self.transitions.len() > max {
                        return Err(limit_error(format!(
                            "The diagram has more than {max} transitions, the limit. The limit is set by the page or app that renders the diagram."
                        )));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn node(&mut self, item: &StateItem, parent: Option<&str>) -> R<()> {
        let id = item.id.as_str();
        let mut drawn = false;
        let r = match self.record_index.get(id) {
            Some(&r) => r,
            None => {
                let mut shape = match item.start {
                    Some(true) => Shape::Start,
                    Some(false) => Shape::End,
                    None => Shape::Rect,
                };
                if item.ty != ItemType::Default {
                    shape = match item.ty {
                        ItemType::Fork => Shape::Fork,
                        ItemType::Join => Shape::Join,
                        ItemType::Choice => Shape::Choice,
                        ItemType::Divider => Shape::Divider,
                        _ => Shape::None,
                    };
                }
                let (classes, styles) = self
                    .table
                    .get(id)
                    .map(|e| (e.classes.clone(), e.styles.clone()))
                    .unwrap_or_default();
                self.records.push(GraphNode {
                    id: id.to_string(),
                    ast: item.ast.clone(),
                    shape,
                    description: NodeDesc::Str(id.to_string()),
                    markdown: Vec::new(),
                    is_group: false,
                    region: false,
                    dir: None,
                    parent: None,
                    classes,
                    styles,
                    embed: None,
                    content: false,
                });
                let r = self.records.len() - 1;
                self.record_index.insert(id.to_string(), r);
                drawn = !id.is_empty() && id != "</join></fork>" && id != "</choice>";
                if drawn {
                    self.nodes.push(r);
                }
                r
            }
        };
        let content = item.doc.is_some() || item.description.truthy();
        self.block_mention(r, item, content)?;
        self.describe(r, &item.description, item.markdown);
        self.records[r].content |= content;
        if !self.records[r].is_group && item.doc.is_some() {
            self.group(r, item, parent);
        }
        if drawn && !self.records[r].region {
            self.states += 1;
            let max = self.limits.max_nodes;
            if self.states > max {
                return Err(limit_error(format!(
                    "The diagram has more than {max} states, the limit. The limit is set by the page or app that renders the diagram."
                )));
            }
        }
        if let Some(p) = parent.filter(|p| *p != "root") {
            if !self.holds(id, p) {
                self.records[r].parent = Some(p.to_string());
            }
        }
        if let Some(note) = &item.note {
            self.notes.push(StateNote {
                ast: note.ast.clone(),
                target: id.to_string(),
                left: note.position == "left of",
                text: note.text.clone(),
            });
            self.edge_count += 1;
        }
        Ok(())
    }

    /// `blockMention`: a plain mention of a block's id refers to it; a second block, or a
    /// description or statements for the same id, is an error: the id names two things.
    fn block_mention(&mut self, r: usize, item: &StateItem, content: bool) -> R<()> {
        let rec = &mut self.records[r];
        let id = &item.id;
        let message = match (&item.embed, &rec.embed) {
            (None, None) => return Ok(()),
            (Some(_), Some(_)) => {
                format!("Duplicate block id `{id}`: another `mermaid {id}` block has it. Give each block its own id.")
            }
            (Some(title), None) if !rec.content => {
                rec.embed = Some(title.clone());
                rec.ast = item.ast.clone();
                return Ok(());
            }
            (None, Some(_)) if !content => return Ok(()),
            _ => format!("Duplicate id `{id}`: it names the `mermaid {id}` block, so it cannot also be a composite state or a state with a description. Rename the state, or drop its description and body to refer to the block."),
        };
        Err(syntax_error(self.src, 0, message))
    }

    /// Whether the scope `scope` is the state `id` or sits inside it (#688).
    fn holds(&self, id: &str, scope: &str) -> bool {
        let mut at = Some(scope);
        let mut steps = 0;
        while let Some(s) = at {
            if s == id {
                return true;
            }
            steps += 1;
            if steps > self.records.len() {
                return false;
            }
            at = self
                .record_index
                .get(s)
                .and_then(|&r| self.records[r].parent.as_deref());
        }
        false
    }

    /// The description of one mention, as `dataFetcher` adds it to the node.
    fn describe(&mut self, r: usize, d: &Desc, markdown: bool) {
        let rec = &mut self.records[r];
        if d.truthy() {
            if markdown {
                let at = match &rec.description {
                    NodeDesc::Str(s) => usize::from(!s.is_empty() && *s != rec.id),
                    NodeDesc::Arr(v) => v.len(),
                };
                rec.markdown.push(at);
            }
            match &mut rec.description {
                NodeDesc::Arr(v) => {
                    rec.shape = Shape::WithDesc;
                    v.extend(d.flat());
                }
                NodeDesc::Str(s) if !s.is_empty() => {
                    rec.shape = Shape::WithDesc;
                    let lines = if *s == rec.id {
                        d.flat()
                    } else {
                        let mut v = vec![s.clone()];
                        v.extend(d.flat());
                        v
                    };
                    rec.description = NodeDesc::Arr(lines);
                }
                NodeDesc::Str(_) => {
                    rec.shape = Shape::Rect;
                    rec.description = match d {
                        Desc::Many(v) => NodeDesc::Arr(v.clone()),
                        Desc::One(s) => NodeDesc::Str(s.clone()),
                        Desc::None => NodeDesc::Str(String::new()),
                    };
                }
            }
        }
        if let NodeDesc::Arr(v) = &rec.description {
            if v.len() == 1 && rec.shape == Shape::WithDesc {
                rec.shape = if rec.is_group {
                    Shape::Group
                } else {
                    Shape::Rect
                };
            }
        }
    }

    /// The first mention with statements makes the node a composite (or a region).
    fn group(&mut self, r: usize, item: &StateItem, parent: Option<&str>) {
        let dir = dir_of(item.doc.as_ref());
        let rec = &mut self.records[r];
        rec.is_group = true;
        if dir.is_some() {
            rec.dir = dir;
        }
        match parent {
            Some(p) if item.ty == ItemType::Divider => {
                rec.shape = Shape::Divider;
                rec.region = true;
                self.regions.push(StateRegion {
                    id: rec.id.clone(),
                    ast: item.ast.clone(),
                    parent: p.to_string(),
                    dir,
                });
            }
            _ => {
                rec.shape = Shape::Group;
                if item.ast.starts_with("s:") {
                    rec.ast = item.ast.clone();
                }
            }
        }
    }

    fn build(mut self, mut root: Vec<Item>) -> R<StateModel> {
        let direction = dir_of(Some(&root)).unwrap_or(Dir::TB);
        let mut top = StateItem::new("root".into(), ItemType::Default, Desc::None, "doc".into());
        top.doc = Some(std::mem::take(&mut root));
        self.translate_state("root", &mut top, true);
        self.extract(top.doc.as_deref().unwrap_or(&[]));
        self.fetch(&top, None)?;
        let mut states = Vec::with_capacity(self.nodes.len());
        for &r in &self.nodes {
            let n = &self.records[r];
            if n.region {
                continue;
            }
            let lines = match &n.description {
                NodeDesc::Str(s) => vec![s.clone()],
                NodeDesc::Arr(v) => v.clone(),
            };
            if n.is_group && lines.len() > 1 {
                return Err(syntax_error(
                    self.src,
                    0,
                    format!(
                        "A composite state takes one description, and `{}` has {}: remove the extra ones.",
                        n.id,
                        lines.len()
                    ),
                ));
            }
            let kind = if n.embed.is_some() {
                StateKind::Embed
            } else if n.is_group {
                StateKind::Composite
            } else {
                match n.shape {
                    Shape::Start => StateKind::Start,
                    Shape::End => StateKind::End,
                    Shape::Fork => StateKind::Fork,
                    Shape::Join => StateKind::Join,
                    Shape::Choice => StateKind::Choice,
                    _ => StateKind::Plain,
                }
            };
            let descriptions = if lines.len() == 1 && lines[0] == n.id {
                Vec::new()
            } else {
                lines
            };
            states.push(StateNode {
                id: n.id.clone(),
                ast: n.ast.clone(),
                kind,
                descriptions,
                markdown: n.markdown.clone(),
                parent: n.parent.clone(),
                classes: n.classes.clone(),
                styles: n.styles.clone(),
                dir: if n.is_group { n.dir } else { None },
                title: n.embed.clone().unwrap_or_default(),
            });
        }
        Ok(StateModel {
            direction,
            states,
            regions: self.regions,
            transitions: self.transitions,
            notes: self.notes,
            classes: self.classes,
            links: self.links,
            title: None,
            acc_title: String::new(),
            acc_descr: String::new(),
            embeds: Vec::new(),
        })
    }
}

/// Parses a state diagram (`parseState`), rejecting it at its first error.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<StateModel> {
    let from = pre.body_start.min(src.len());
    let body = &src[from..];
    let prepared = Prepared::of_body(body);
    let char_bytes: Vec<usize> = body.char_indices().map(|(i, _)| from + i).collect();
    let origin: Vec<usize> = prepared
        .origin
        .iter()
        .map(|&c| char_bytes.get(c).copied().unwrap_or(src.len()))
        .collect();
    let toks = lex(&prepared.text);
    let mut p = Parser {
        src,
        text: &prepared.text,
        origin,
        toks,
        i: 0,
        ids: AstIds::default(),
        region_count: HashMap::new(),
        dividers: 0,
        limits,
        acc_title: String::new(),
        acc_descr: String::new(),
        embeds: Vec::new(),
        folds: Vec::new(),
    };
    p.header()?;
    let mut items = Vec::new();
    p.document(None, &mut items)?;
    p.apply_folds()?;
    let builder = Builder {
        src,
        limits,
        table: HashMap::new(),
        classes: Vec::new(),
        class_index: HashMap::new(),
        links: Vec::new(),
        records: Vec::new(),
        record_index: HashMap::new(),
        nodes: Vec::new(),
        regions: Vec::new(),
        transitions: Vec::new(),
        notes: Vec::new(),
        edge_count: 0,
        states: 0,
    };
    let mut model = builder.build(items)?;
    model.title = pre
        .front_matter
        .as_ref()
        .and_then(|f| f.title.clone())
        .filter(|t| !t.is_empty());
    model.acc_title = p.acc_title;
    model.acc_descr = p.acc_descr;
    model.embeds = p.embeds;
    Ok(model)
}
