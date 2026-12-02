//! `org.eclipse.elk.alg.common.nodespacing`: node label placement, port
//! placement and node sizing, plus node margins.
//!
//! Java works through `GraphAdapter`s; the only graph used here is the
//! layered graph, so the code works on [`l_graph_adapters`] over the arena.

pub(crate) mod cellsystem;
pub(crate) mod internal;
pub(crate) mod l_graph_adapters;
pub(crate) mod node_dimension_calculation;
pub(crate) mod node_label_and_size_calculator;
pub(crate) mod node_margin_calculator;
