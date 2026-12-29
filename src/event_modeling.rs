//! Event Modeling diagrams (`eventmodeling`).

mod bold;
mod parser;
mod svg;

use crate::config::DiagramConfig;
pub use parser::parse;
pub(crate) use parser::parse_with_keywords;
pub use svg::render;

/// Frames, data, notes and scenarios in an Event Modeling diagram.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct EventModeling {
    pub frames: Vec<Frame>,
    pub entities: Vec<String>,
    pub data: Vec<DataBlock>,
    pub notes: Vec<Note>,
    pub scenarios: Vec<Scenario>,
    pub title: Option<String>,
    pub config: DiagramConfig,
}

/// A frame identifies an entity instance and optionally supplies its data and incoming links.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Frame {
    pub id: String,
    pub kind: FrameKind,
    pub entity_type: EntityType,
    pub entity: String,
    pub sources: Vec<String>,
    pub data_reference: Option<String>,
    pub inline_data: Option<Data>,
}

/// Time frames infer an incoming link across lanes when their sources are omitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    Time,
    Reset,
}

/// Role of an entity in the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityType {
    Ui,
    Processor,
    Command,
    ReadModel,
    Event,
}

/// Optional data format annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataFormat {
    Json,
    JsObject,
    Figma,
    Salt,
    Uri,
    Markdown,
    Html,
    Text,
}

/// A data payload, including the original delimiters.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Data {
    pub format: Option<DataFormat>,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DataBlock {
    pub id: String,
    pub data: Data,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Note {
    pub frame: String,
    pub data: Data,
}

/// A Given/When/Then scenario associated with a frame.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Scenario {
    pub frame: String,
    pub given: Vec<Step>,
    pub when: Vec<Step>,
    pub then: Vec<Step>,
}

/// A typed reference to a model entity.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Step {
    pub entity_type: EntityType,
    pub entity: String,
}
