//! Block diagrams.
//!
//! Ports `@mermaid-js/diagram-block`: `src/model.ts`, `src/parser/builder.ts` and the value
//! decoding of `src/parser/text.ts` here. The statements are read by the Mermaid 12 Jison grammar
//! of this crate (`crate::block::statements`), which hands them in source order as Mermaid 13's
//! parser hands them to its `ModelBuilder`; the builder's rules (merging later mentions,
//! generated `id-<n>` ids in source order, classes for later ids, styles applied last, D445's
//! caps) are Mermaid 13's. The layout (`src/layout/*.ts`, `src/shapes/*.ts`) is in [`layout`]
//! and [`shapes`], the render (`src/render/*.ts`, `src/styles.ts`) in [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod render;
mod shapes;

use std::collections::HashMap;

use crate::block::{Rec, V};
use crate::source::{ENTITY_CLOSE, ENTITY_NUM_OPEN, ENTITY_OPEN};
use crate::v13::core::config::Plugin;
use crate::v13::core::pipeline::{limit_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::theme::DiagramTable;
use crate::v13::shared::parser::rule::escape_id;
use crate::Result;

pub(crate) use ascii::ascii;
pub(crate) use render::render;

/// The block theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::BLOCK_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::BLOCK_SECTION,
    defaults: Some(generated::block_config_defaults),
    layout: generated::BLOCK_LAYOUT,
};

/// `MAX_SPAN` (D445).
const MAX_SPAN: f64 = 1_000.0;
/// `MAX_SPACE_CELLS` (D445).
const MAX_SPACE_CELLS: f64 = 100_000.0;
/// The most grid cells laid out (spaces count once per cell): a guard of this port against a
/// source of `space:100000` lines, which Mermaid 13 lays out cell by cell.
const MAX_CELLS: f64 = 1_000_000.0;

/// v12's block types (`BlockType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlockType {
    Na,
    Square,
    Round,
    Circle,
    RectLeftInvArrow,
    Diamond,
    Hexagon,
    Stadium,
    Subroutine,
    Cylinder,
    DoubleCircle,
    LeanRight,
    LeanLeft,
    Trapezoid,
    InvTrapezoid,
    BlockArrow,
    Composite,
    Space,
}

impl BlockType {
    /// The type v12's `typeStr2Type` named (`kind` of a parsed node).
    fn of(kind: &str) -> Self {
        match kind {
            "square" => Self::Square,
            "round" => Self::Round,
            "circle" => Self::Circle,
            "rect_left_inv_arrow" => Self::RectLeftInvArrow,
            "diamond" => Self::Diamond,
            "hexagon" => Self::Hexagon,
            "stadium" => Self::Stadium,
            "subroutine" => Self::Subroutine,
            "cylinder" => Self::Cylinder,
            "doublecircle" => Self::DoubleCircle,
            "lean_right" => Self::LeanRight,
            "lean_left" => Self::LeanLeft,
            "trapezoid" => Self::Trapezoid,
            "inv_trapezoid" => Self::InvTrapezoid,
            "block_arrow" => Self::BlockArrow,
            _ => Self::Na,
        }
    }
}

/// One block (`Block`), its children as indexes into [`BlockModel::blocks`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Block {
    pub(crate) ast: String,
    pub(crate) id: String,
    pub(crate) ty: BlockType,
    pub(crate) label: String,
    pub(crate) span: f64,
    pub(crate) columns: Option<f64>,
    pub(crate) cells: Option<f64>,
    pub(crate) directions: Vec<String>,
    pub(crate) classes: Vec<String>,
    pub(crate) styles: Vec<String>,
    pub(crate) color_index: Option<usize>,
    pub(crate) children: Vec<usize>,
}

impl Block {
    pub(crate) fn is_composite(&self) -> bool {
        self.ty == BlockType::Composite
    }
}

/// `BlockEdge`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BlockEdge {
    pub(crate) ast: String,
    pub(crate) id: String,
    pub(crate) start: String,
    pub(crate) end: String,
    pub(crate) label: String,
    pub(crate) arrow_start: &'static str,
    pub(crate) arrow_end: &'static str,
    pub(crate) thick: bool,
    pub(crate) dotted: bool,
}

/// `BlockClassDef`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClassDef {
    pub(crate) id: String,
    pub(crate) styles: Vec<String>,
    pub(crate) text_styles: Vec<String>,
}

/// `BlockModel`: the blocks in an arena, the top level's in `top`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BlockModel {
    pub(crate) blocks: Vec<Block>,
    pub(crate) top: Vec<usize>,
    pub(crate) columns: f64,
    pub(crate) edges: Vec<BlockEdge>,
    pub(crate) class_defs: Vec<ClassDef>,
}

/// v12's entity markers back to the entities as written (`#35;` reads `&#35;`).
fn entities_as_written(s: &str) -> String {
    if !s.contains(ENTITY_OPEN) {
        return s.to_string();
    }
    s.replace(ENTITY_NUM_OPEN, "&#")
        .replace(ENTITY_OPEN, "&")
        .replace(ENTITY_CLOSE, ";")
}

/// `classStyles`.
fn class_styles(css: &str) -> (Vec<String>, Vec<String>) {
    let mut styles = Vec::new();
    let mut text_styles = Vec::new();
    for attrib in css.split(',') {
        let fixed = match attrib.find(';') {
            Some(i) => format!("{}{}", &attrib[..i], &attrib[i + 1..]),
            None => attrib.to_string(),
        };
        let fixed = js_trim(&fixed).to_string();
        if attrib.contains("color") {
            text_styles.push(
                fixed
                    .replacen("fill", "bgFill", 1)
                    .replacen("color", "fill", 1),
            );
        }
        styles.push(fixed);
    }
    (styles, text_styles)
}

/// Where new blocks of a level go.
#[derive(Clone, Copy)]
enum Into {
    Top,
    Block(usize),
}

/// `ModelBuilder`.
struct Builder<'l> {
    limits: &'l Limits,
    blocks: Vec<Block>,
    top: Vec<usize>,
    by_id: HashMap<String, usize>,
    pending: HashMap<String, Vec<String>>,
    class_defs: Vec<ClassDef>,
    class_index: HashMap<String, usize>,
    styles: Vec<(Vec<String>, String)>,
    edges: Vec<BlockEdge>,
    edge_count: HashMap<(String, String), usize>,
    columns: f64,
    generated: usize,
    next_color: usize,
    cells: f64,
}

impl Builder<'_> {
    fn next_id(&mut self) -> String {
        self.generated += 1;
        format!("id-{}", self.generated)
    }

    fn span(value: f64) -> f64 {
        if value == 0.0 {
            1.0
        } else if value > MAX_SPAN {
            MAX_SPAN
        } else {
            value
        }
    }

    fn take_classes(&mut self, id: &str) -> Vec<String> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        self.pending.remove(id).unwrap_or_default()
    }

    fn register(&mut self, block: Block, into: Into) -> Result<usize> {
        let i = self.blocks.len();
        self.by_id.insert(block.id.clone(), i);
        self.cells += block.cells.unwrap_or(1.0);
        self.blocks.push(block);
        match into {
            Into::Top => self.top.push(i),
            Into::Block(p) => self.blocks[p].children.push(i),
        }
        if self.blocks.len() > self.limits.max_nodes {
            return Err(limit_error(format!(
                "The diagram has more than {} blocks, the limit.",
                self.limits.max_nodes
            )));
        }
        if self.cells > MAX_CELLS {
            return Err(limit_error(format!(
                "The diagram has more than {MAX_CELLS} grid cells, the limit."
            )));
        }
        Ok(i)
    }

    fn merge(&mut self, i: usize, ty: BlockType, label: String) {
        let b = &mut self.blocks[i];
        if ty != BlockType::Na {
            b.ty = ty;
        }
        if label != b.id {
            b.label = label;
        }
    }

    fn block(&self, id: String, ty: BlockType, label: String, span: f64, dirs: &[String]) -> Block {
        Block {
            ast: format!("block:{}", escape_id(&id)),
            id,
            ty,
            label,
            span,
            columns: None,
            cells: None,
            directions: dirs.iter().map(|d| js_trim(d).to_string()).collect(),
            classes: Vec::new(),
            styles: Vec::new(),
            color_index: None,
            children: Vec::new(),
        }
    }

    /// `mention`: a block's first mention creates it, a later one merges into it.
    fn mention(&mut self, r: &Rec, span: Option<f64>, into: Into) -> Result<()> {
        let name = r.id.clone().unwrap_or_else(|| "undefined".into());
        let ty = BlockType::of(r.kind.as_deref().unwrap_or(""));
        let label = match r.label.as_deref() {
            None | Some("") => name.clone(),
            Some(l) => entities_as_written(l),
        };
        if let Some(&i) = self.by_id.get(&name) {
            self.merge(i, ty, label);
            return Ok(());
        }
        let mut b = self.block(
            name.clone(),
            ty,
            label,
            span.unwrap_or(1.0),
            r.directions.as_deref().unwrap_or(&[]),
        );
        b.classes = self.take_classes(&name);
        self.register(b, into)?;
        Ok(())
    }

    fn edge(&mut self, start: String, end: String, link: &Rec) {
        let key = (start, end);
        let n = {
            let c = self.edge_count.entry(key.clone()).or_insert(0);
            *c += 1;
            *c
        };
        let (start, end) = key;
        let base = format!("edge:{}->{}", escape_id(&start), escape_id(&end));
        let ast = if n == 1 { base } else { format!("{base}@{n}") };
        self.edges.push(BlockEdge {
            ast,
            id: format!("{n}-{start}-{end}"),
            label: link
                .label
                .as_deref()
                .map(entities_as_written)
                .unwrap_or_default(),
            start,
            end,
            arrow_start: arrow_of(&link.arrow_start, "arrow_open"),
            arrow_end: arrow_of(&link.arrow_end, ""),
            thick: link.thickness == "thick",
            dotted: link.pattern == "dotted",
        });
    }

    /// The statements in order; returns the name of the last block a plain mention named (a
    /// chain's last block).
    fn statements(&mut self, list: &[V], into: Into, depth: usize) -> Result<Option<String>> {
        let mut last = None;
        // Where the next edge starts when its first node is a chain (`a --> b --> c`).
        let mut chain_end: Option<String> = None;
        for v in list {
            match v {
                // v12's `[nodeA, edge, nodeB]`, sometimes flattened into the statements.
                V::List(items) => last = self.statements(items, into, depth)?,
                V::Obj(r) if r.chain.is_some() => {
                    let chain = r.chain.as_deref().unwrap_or_default();
                    chain_end = self.statements(chain, into, depth)?;
                }
                V::Obj(r) if r.kind.as_deref() == Some("edge") => {
                    let start = chain_end
                        .take()
                        .or_else(|| r.start.clone())
                        .unwrap_or_else(|| "undefined".into());
                    let end = r.end.clone().unwrap_or_else(|| "undefined".into());
                    self.edge(start, end, r);
                    if self.edges.len() > self.limits.max_edges {
                        return Err(limit_error(format!(
                            "The diagram has more than {} edges, the limit.",
                            self.limits.max_edges
                        )));
                    }
                }
                V::Obj(r) => last = self.statement(r, into, depth)?,
                _ => {}
            }
        }
        Ok(last)
    }

    fn statement(&mut self, r: &Rec, into: Into, depth: usize) -> Result<Option<String>> {
        match r.kind.as_deref().unwrap_or("") {
            "space" => {
                let id = self.next_id();
                let cells = r.width.unwrap_or(1.0).min(MAX_SPACE_CELLS);
                let mut b = self.block(id.clone(), BlockType::Space, String::new(), 1.0, &[]);
                b.cells = Some(cells);
                b.classes = self.take_classes(&id);
                self.register(b, into)?;
            }
            "column-setting" => {
                let mut columns = r.columns.unwrap_or(-1.0);
                if columns == 0.0 {
                    columns = -1.0;
                }
                match into {
                    Into::Block(p) => self.blocks[p].columns = Some(columns),
                    Into::Top => self.columns = columns,
                }
            }
            "composite" => {
                if depth + 1 > self.limits.max_depth {
                    return Err(limit_error(format!(
                        "The diagram nests deeper than {} levels, the limit.",
                        self.limits.max_depth
                    )));
                }
                let at = if r.width_in_columns.is_none() {
                    // An anonymous `block … end`.
                    let id = self.next_id();
                    let mut b =
                        self.block(id.clone(), BlockType::Composite, String::new(), 1.0, &[]);
                    b.classes = self.take_classes(&id);
                    b.color_index = Some(self.next_color);
                    self.next_color += 1;
                    self.register(b, into)?
                } else {
                    let name = r.id.clone().unwrap_or_else(|| "undefined".into());
                    let label = r
                        .label
                        .as_deref()
                        .map(entities_as_written)
                        .unwrap_or_default();
                    if let Some(&i) = self.by_id.get(&name) {
                        self.merge(i, BlockType::Composite, label);
                        if self.blocks[i].color_index.is_none() {
                            self.blocks[i].color_index = Some(self.next_color);
                            self.next_color += 1;
                        }
                        i
                    } else {
                        let span = Self::span(r.width_in_columns.unwrap_or(1.0));
                        let mut b = self.block(
                            name.clone(),
                            BlockType::Composite,
                            label,
                            span,
                            r.directions.as_deref().unwrap_or(&[]),
                        );
                        b.classes = self.take_classes(&name);
                        b.color_index = Some(self.next_color);
                        self.next_color += 1;
                        self.register(b, into)?
                    }
                };
                if let Some(children) = &r.children {
                    self.statements(children, Into::Block(at), depth + 1)?;
                }
            }
            "classDef" => {
                let name = js_trim(r.id.as_deref().unwrap_or("")).to_string();
                let (styles, text_styles) = class_styles(&r.css);
                if let Some(&i) = self.class_index.get(&name) {
                    self.class_defs[i].styles.extend(styles);
                    self.class_defs[i].text_styles.extend(text_styles);
                } else {
                    self.class_index.insert(name.clone(), self.class_defs.len());
                    self.class_defs.push(ClassDef {
                        id: name,
                        styles,
                        text_styles,
                    });
                }
            }
            "applyClass" => {
                let class = js_trim(&r.style_class).to_string();
                for part in r.id.as_deref().unwrap_or("").split(',') {
                    let name = js_trim(part);
                    if name.is_empty() {
                        continue;
                    }
                    if let Some(&i) = self.by_id.get(name) {
                        self.blocks[i].classes.push(class.clone());
                    } else {
                        self.pending
                            .entry(name.to_string())
                            .or_default()
                            .push(class.clone());
                    }
                }
            }
            "applyStyles" => {
                let targets =
                    r.id.as_deref()
                        .unwrap_or("")
                        .split(',')
                        .map(js_trim)
                        .filter(|n| !n.is_empty())
                        .map(str::to_string)
                        .collect();
                self.styles
                    .push((targets, js_trim(&r.styles_str).to_string()));
            }
            _ => {
                let span = r.width_in_columns.map(Self::span);
                self.mention(r, span, into)?;
                return Ok(r.id.clone());
            }
        }
        Ok(None)
    }

    /// `finish`: every `style`, in order, after the last statement.
    fn finish(mut self) -> BlockModel {
        for (targets, styles) in std::mem::take(&mut self.styles) {
            if styles.is_empty() {
                continue;
            }
            let parsed: Vec<String> = styles.split(',').map(str::to_string).collect();
            for t in &targets {
                if let Some(&i) = self.by_id.get(t) {
                    self.blocks[i].styles = parsed.clone();
                }
            }
        }
        BlockModel {
            blocks: self.blocks,
            top: self.top,
            columns: self.columns,
            edges: self.edges,
            class_defs: self.class_defs,
        }
    }
}

/// An arrowhead v12's grammar decoded (`decodeLink` decodes it alike), as a static name.
fn arrow_of(s: &str, none: &'static str) -> &'static str {
    match s {
        "arrow_point" => "arrow_point",
        "arrow_cross" => "arrow_cross",
        "arrow_circle" => "arrow_circle",
        _ => none,
    }
}

/// Parses a block diagram into Mermaid 13's model.
pub(crate) fn parse(src: &str, _pre: &Preprocessed, limits: &Limits) -> Result<BlockModel> {
    let statements = crate::block::statements(src)?;
    let mut b = Builder {
        limits,
        blocks: Vec::new(),
        top: Vec::new(),
        by_id: HashMap::new(),
        pending: HashMap::new(),
        class_defs: Vec::new(),
        class_index: HashMap::new(),
        styles: Vec::new(),
        edges: Vec::new(),
        edge_count: HashMap::new(),
        columns: -1.0,
        generated: 0,
        next_color: 0,
        cells: 0.0,
    };
    b.statements(&statements, Into::Top, 0)?;
    Ok(b.finish())
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let nested = format!("block\n{}A\n{}", "block\n".repeat(150), "end\n".repeat(150));
        let deep = format!("block\n{}A\n{}", "block\n".repeat(20), "end\n".repeat(20));
        let spaces = format!("block\n{}", "space:100000\n".repeat(50));
        let edges: String = (0..3_000)
            .map(|i| format!("  a{i} --> a{}\n", i + 1))
            .collect();
        let edges = format!("block\n{edges}");
        let sources = [
            nested.as_str(),
            deep.as_str(),
            spaces.as_str(),
            edges.as_str(),
            "block",
            "block\n  A --> A",
            "block\n  columns 0\n  A:0 B:5000",
            "block\n  A<[\"x\"]>(x, y)\n  B<[\"y\"]>(nowhere)",
            "block\n  block:A\n  end\n  A((\"c\"))\n  A --> A",
            "block\n  style X fill:#f00\n  class Y z\n  classDef z color:red",
            "block\n  A -- \" \" --> B",
            "---\nconfig:\n  block:\n    padding: -1\n---\nblock\n  A B",
            "---\nconfig:\n  block:\n    padding: 1e9\n---\nblock\n  A B",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
