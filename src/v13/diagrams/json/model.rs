//! The JSON diagram model: `packages/diagram-json/src/model.ts`. The values live in one arena,
//! the document's root first; an object or an array holds the indices of its values. Every
//! value keeps its path (D793) and its AST id. YAML aliases are not ported (no YAML diagram).

use crate::v13::core::layout::types::Dir;

/// A value of the document: `JsonValue` without the YAML alias.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Val {
    /// A string, escapes decoded. A lone surrogate escape is held as a char of the
    /// supplementary private use area B (see [`LONE_SURROGATE`]).
    Str(String),
    /// A number as written.
    Num(String),
    Bool(bool),
    Null,
    /// The members in source order, a repeated key kept: the key and the value's index.
    Object(Vec<(String, usize)>),
    /// The items' indices.
    Array(Vec<usize>),
}

/// Where a lone UTF-16 surrogate (`"\ud800"`, which JavaScript strings hold and Rust strings
/// cannot) is kept: `LONE_SURROGATE + (unit - 0xD800)`, a char of plane 16.
pub(crate) const LONE_SURROGATE: u32 = 0x10_0000;

/// The lone surrogate unit a char stands for, if it is one of [`LONE_SURROGATE`]'s.
pub(crate) fn lone_surrogate(c: char) -> Option<u32> {
    let c = c as u32;
    (LONE_SURROGATE..LONE_SURROGATE + 0x800)
        .contains(&c)
        .then(|| c - LONE_SURROGATE + 0xD800)
}

/// `JsonValueBase` with its value.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Node {
    /// `fruits[0].details`; `$` for the document.
    pub path: String,
    /// The path, with `@n` on the later ones of a repeated key.
    pub ast: String,
    pub value: Val,
}

impl Node {
    /// Whether the value is a non-empty object or array (`nested`).
    pub(crate) fn nested(&self) -> bool {
        match &self.value {
            Val::Object(m) => !m.is_empty(),
            Val::Array(a) => !a.is_empty(),
            _ => false,
        }
    }
}

/// `JsonStyled`: a value a `class` or `style` names.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Styled {
    pub ast: String,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

/// `JsonModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct JsonModel {
    /// The arena; `root` indexes it.
    pub nodes: Vec<Node>,
    pub root: Option<usize>,
    /// The front-matter `title`: the root box's header.
    pub title: Option<String>,
    pub direction: Dir,
    /// One per name, in the order the names first appear.
    pub class_defs: Vec<(String, Vec<String>)>,
    pub styled: Vec<Styled>,
    pub folded: Vec<String>,
    pub expanded: Vec<String>,
    pub acc_title: String,
    pub acc_descr: String,
}
