//! Formulas between `$$` in labels (`packages/plugin-math`): MathJax 4.1.3's TeX input and SVG
//! output, drawn as plain paths.

use std::cell::Cell;

mod lengths;
mod mml;
mod operators;
mod output;
mod tex;

/// TeX that MathJax does not read, or output Mermaid does not take: the label keeps the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Refused;

pub(crate) use output::{Font, Formula};

/// What the formulas of one diagram may cost together: about 20,000 short ones, or a few that
/// go to the limits of a single one.
const MAX_COST: usize = 4_000_000;

/// The work done for the formulas of a diagram so far.
#[derive(Debug, Default)]
pub(crate) struct Cost(Cell<usize>);

impl Cost {
    /// Adds `work`, and whether that is still within the limit.
    pub(crate) fn add(&self, work: usize) -> bool {
        let total = self.0.get().saturating_add(work);
        self.0.set(total);
        total <= MAX_COST
    }
}

/// Typesets a formula, as `typeset` of `engine.ts`.
pub(crate) fn typeset(source: &str, font: &Font, cost: &Cost) -> Result<Formula, Refused> {
    if !cost.add(0) {
        return Err(Refused);
    }
    let (tree, root) = tex::parse(source, cost)?;
    output::typeset(tree, root, font, cost)
}

#[cfg(test)]
mod tests;
