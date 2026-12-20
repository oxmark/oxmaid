//! The layout plugin packages of Mermaid 13.0.0 (`packages/layout-*`): engines a diagram
//! reaches through its `layout` config, with the same contract as core's engines
//! (`core::layout::types`).
//!
//! - [`elk`]: `@mermaid-js/layout-elk`, the `elk` and `elk.<algorithm>` layouts over the
//!   crate's elkjs port (`crate::elk`).
//! - [`tidy_tree`]: `@mermaid-js/layout-tidy-tree`, the `tidy-tree` layout.

pub(crate) mod elk;
pub(crate) mod tidy_tree;
