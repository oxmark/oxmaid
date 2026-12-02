//! A port of ELK's rectangle packing algorithm (`org.eclipse.elk.rectpacking`,
//! ELK 0.12.2): `org.eclipse.elk.alg.rectpacking`.
//!
//! The Java sources are the specification; each Java class maps to a Rust
//! module of the same name in snake case.

// The code follows the Java sources closely, which some lints dislike.
#![allow(
    dead_code,
    clippy::collapsible_else_if,
    clippy::needless_range_loop,
    clippy::too_many_arguments
)]

pub(crate) mod intermediate;
pub(crate) mod options;
pub(crate) mod p1widthapproximation;
pub(crate) mod p2packing;
pub(crate) mod p3whitespaceelimination;
pub(crate) mod rect_packing_layout_provider;
pub(crate) mod util;

#[cfg(test)]
mod tests;
