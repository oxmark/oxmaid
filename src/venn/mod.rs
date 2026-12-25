//! Mermaid Venn diagrams.

mod layout;
mod parser;
mod render;

pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;
use std::collections::BTreeMap;

/// An area-weighted Venn diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct Venn {
    pub title: Option<String>,
    pub regions: Vec<Region>,
    pub text_nodes: Vec<TextNode>,
    pub styles: BTreeMap<Vec<String>, BTreeMap<String, String>>,
    pub config: DiagramConfig,
}

/// A single set or a region shared by more than one set.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub sets: Vec<String>,
    pub size: f64,
    pub label: Option<String>,
}

/// How many pairs of sets the layout fits for these regions, which
/// [`crate::RenderOptions::max_edges`] limits: the pairs its sets form or the
/// pairs its unions list, whichever is larger. A region written again is also
/// fitted against each of its repeats.
pub(crate) fn fitted_pairs<'a>(regions: impl Iterator<Item = &'a [String]>) -> usize {
    let pairs = |n: usize| n * n.saturating_sub(1) / 2;
    let (mut sets, mut in_unions, mut repeats) = (0, 0, 0);
    let mut seen = std::collections::HashSet::new();
    for region in regions {
        if region.len() == 1 {
            sets += 1;
        } else {
            in_unions += pairs(region.len());
            repeats += usize::from(!seen.insert(region));
        }
    }
    pairs(sets).max(in_unions) + pairs(repeats + 1)
}

/// Additional text in a Venn region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextNode {
    pub sets: Vec<String>,
    pub id: String,
    pub label: Option<String>,
}
