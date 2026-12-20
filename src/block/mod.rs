//! Mermaid block diagrams, ported from Mermaid 12.3's `diagrams/block`.
//!
//! [`parse`] runs Mermaid's own Jison tables for `block.jison` and its
//! `BlockDB` (`populateBlockDatabase`), [`render`] ports `blockRenderer`,
//! the block `layout` and the shared `rendering-util` node shapes, labels and
//! edges the renderer draws with.

mod parser;
mod render;
mod tables;

pub use parser::parse;
pub(crate) use parser::{statements, Rec, V};
pub use render::render;

use crate::config::DiagramConfig;

/// A parsed block diagram: Mermaid's block database.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// Every block object the parser created; [`Block::root`] and the
    /// `children` lists index into it.
    pub nodes: Vec<Node>,
    /// The implicit `root` composite.
    pub root: usize,
    /// The edges, in source order.
    pub edges: Vec<Edge>,
    /// `classDef` style classes, in definition order.
    pub classes: Vec<ClassDef>,
    pub config: DiagramConfig,
}

impl Block {
    /// The block registered under `id` in Mermaid's block database.
    pub fn block(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.registered && n.id == id)
    }
}

/// One block (a cell, a space or a composite), as `BlockDB` stores it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    pub id: String,
    pub label: String,
    /// Mermaid's block type: `square`, `round`, `circle`, `composite`,
    /// `space`, `block_arrow`, `na`...
    pub kind: String,
    /// Nested blocks, in layout order (indexes into [`Block::nodes`]).
    pub children: Vec<usize>,
    /// `columns N` (`-1` for `auto`).
    pub columns: Option<f64>,
    /// `:N` span.
    pub width_in_columns: Option<f64>,
    /// Block-arrow directions, as written.
    pub directions: Option<Vec<String>>,
    /// Applied `class` names.
    pub classes: Vec<String>,
    /// `style` declarations.
    pub styles: Option<Vec<String>>,
    /// Palette slot of a composite.
    pub color_index: Option<usize>,
    /// Whether the block database holds this object (redeclared blocks and
    /// their nested blocks are parsed but never laid out).
    pub registered: bool,
}

impl Node {
    /// The block-arrow head directions this block was declared with.
    pub fn arrow_directions(&self) -> Vec<Direction> {
        let mut out = Vec::new();
        for d in self.directions.iter().flatten() {
            let push = |out: &mut Vec<Direction>, d| {
                if !out.contains(&d) {
                    out.push(d);
                }
            };
            match d.as_str() {
                "x" => {
                    push(&mut out, Direction::Right);
                    push(&mut out, Direction::Left);
                }
                "y" => {
                    push(&mut out, Direction::Up);
                    push(&mut out, Direction::Down);
                }
                "right" => push(&mut out, Direction::Right),
                "left" => push(&mut out, Direction::Left),
                "up" => push(&mut out, Direction::Up),
                "down" => push(&mut out, Direction::Down),
                _ => {}
            }
        }
        out
    }
}

/// Head direction on an arrow-shaped block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// One relationship between blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    /// `<count>-<from>-<to>`.
    pub id: String,
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    /// `arrow_point`, `arrow_circle`, `arrow_cross` or empty.
    pub arrow_end: String,
    /// `arrow_point`, `arrow_circle`, `arrow_cross` or `arrow_open`.
    pub arrow_start: String,
    /// `normal` or `thick`.
    pub thickness: String,
    /// `solid` or `dotted`.
    pub pattern: String,
}

/// A `classDef`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassDef {
    pub id: String,
    pub styles: Vec<String>,
    pub text_styles: Vec<String>,
}
