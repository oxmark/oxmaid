//! `shared/src/parser/flow*.ts`: the flow family, flowchart and the diagrams whose v12 grammar
//! was cut from `flow.jison` (agentflow, swimlane). See `src/v13/README.md` ("The flow
//! parser") for how a dialect plugs in.
//!
//! - [`kinds`]: token kinds ([`kinds::K`]), start conditions, character classes, shape names;
//! - [`lexer`]: [`lexer::FlowLexer`] and the [`lexer::LexDialect`] a diagram implements;
//! - [`model`]: [`model::BuilderBase`], v12 FlowDB's common statements, and the
//!   [`model::FlowBuilder`] trait;
//! - [`parser`]: [`parser::FlowParser`] and the [`parser::ParseDialect`] a diagram implements.

pub(crate) mod kinds;
pub(crate) mod lexer;
pub(crate) mod model;
pub(crate) mod parser;
