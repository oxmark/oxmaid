//! A port of ELK Layered (Eclipse Layout Kernel 0.12.2, as elkjs 0.12.2 runs
//! it inside Mermaid 12.3): `org.eclipse.elk.alg.layered`.
//!
//! The Java sources are the specification. Each Java class maps to a Rust
//! module of the same name in snake case, under the same package directory.
//! Processors are checked one by one against the step oracle (see
//! [`state`] and `tests.rs`).

#![allow(dead_code, clippy::enum_variant_names)]

pub(crate) mod compound;
pub(crate) mod graph;
pub(crate) mod intermediate;
pub(crate) mod options;
pub(crate) mod p1cycles;
pub(crate) mod p2layers;
pub(crate) mod p3order;
pub(crate) mod p4nodes;
pub(crate) mod p5edges;
pub(crate) mod processors;
pub(crate) mod props;
#[cfg(test)]
pub(crate) mod state;
#[cfg(test)]
mod tests;
pub(crate) mod util;

// The import, configuration, driver and export of a layout run.
pub(crate) mod components;
#[cfg(test)]
mod driver_tests;
pub(crate) mod elk_layered;
pub(crate) mod graph_configurator;
pub(crate) mod layered_layout_provider;
pub(crate) mod layered_spacings;
pub(crate) mod recursive_graph_layout_engine;
pub(crate) mod transform;

/// Property keys declared outside `props_list.rs` (next to the processors
/// that own them), for the step oracle. Add each module's `KEYS` here.
#[cfg(test)]
pub(crate) fn extra_keys() -> &'static [&'static [props::Key]] {
    &[
        intermediate::layer_constraint_preprocessor::KEYS,
        compound::cross_hierarchy_edge::KEYS,
        intermediate::label_dummy_switcher::KEYS,
        intermediate::end_label_preprocessor::KEYS,
        intermediate::loops::self_loop_holder::KEYS,
        crate::elk::core::util::box_layout_provider::KEYS,
        crate::elk::rectpacking::options::rect_packing_options::KEYS,
    ]
}
