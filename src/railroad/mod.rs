//! Railroad syntax diagrams from IR, EBNF, ABNF, or PEG rules.

mod parser;
mod render;
mod theme;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Dialect {
    #[default]
    Ir,
    Ebnf,
    Abnf,
    Peg,
}

impl Dialect {
    pub fn header(self) -> &'static str {
        match self {
            Self::Ir => "railroad-beta",
            Self::Ebnf => "railroad-ebnf-beta",
            Self::Abnf => "railroad-abnf-beta",
            Self::Peg => "railroad-peg-beta",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Predicate {
    And,
    Not,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Expression {
    Terminal(String),
    NonTerminal(String),
    Special(String),
    Numeric(String),
    Any,
    Sequence(Vec<Self>),
    Choice(Vec<Self>),
    Optional(Box<Self>),
    Repetition {
        element: Box<Self>,
        min: u64,
        /// `None` denotes unlimited repetition.
        max: Option<u64>,
    },
    Exception {
        included: Box<Self>,
        excluded: Box<Self>,
    },
    Lookahead {
        predicate: Predicate,
        element: Box<Self>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub name: String,
    pub definition: Expression,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Railroad {
    pub dialect: Dialect,
    pub rules: Vec<Rule>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: DiagramConfig,
}
