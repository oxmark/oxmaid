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

/// Property keys declared outside `props_list.rs` (next to the processors
/// that own them), for the step oracle. Add each module's `KEYS` here.
#[cfg(test)]
pub(crate) fn extra_keys() -> &'static [props::Key] {
    static KEYS: std::sync::OnceLock<Vec<props::Key>> = std::sync::OnceLock::new();
    KEYS.get_or_init(|| {
        let mut v = Vec::new();
        v.extend_from_slice(intermediate::label_dummy_switcher::KEYS);
        v.extend_from_slice(intermediate::end_label_preprocessor::KEYS);
        v.extend_from_slice(intermediate::loops::self_loop_holder::KEYS);
        v
    })
}
