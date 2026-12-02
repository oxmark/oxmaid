//! `PackingStrategy`: the phase 2 implementations.

use crate::elk::layered::options::{java_enum, JavaEnum};

java_enum!(
    /// `PackingStrategy`.
    PackingStrategy {
        Compaction = "COMPACTION",
        Simple = "SIMPLE",
        None = "NONE",
    }
);
crate::elk::core::util::java_enum_json!(PackingStrategy);
