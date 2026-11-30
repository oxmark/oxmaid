//! ZenUML sequence diagrams (`zenuml`).

use std::collections::BTreeMap;

use crate::sequence::SequenceDiagram;

mod parser;
mod render;

pub use parser::parse;
pub(crate) use render::render;

/// The ZenUML sequence and its native presentation details.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ZenUml {
    pub sequence: SequenceDiagram,
    /// Custom participant presentation, keyed by ID.
    pub participants: BTreeMap<String, ParticipantDetails>,
    /// A named or implicit caller of top-level messages.
    pub starter: Option<String>,
    /// Dividers and references, keyed by position in the sequence.
    pub markers: BTreeMap<usize, Marker>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParticipantDetails {
    pub annotation: Option<String>,
    pub stereotype: Option<String>,
    pub emoji: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Marker {
    Divider,
    Reference(Vec<String>),
}
