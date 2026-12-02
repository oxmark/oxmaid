//! `WhiteSpaceEliminationStrategy`: the phase 3 implementations.

use crate::elk::layered::options::{java_enum, JavaEnum};

java_enum!(
    /// `WhiteSpaceEliminationStrategy`.
    WhiteSpaceEliminationStrategy {
        EqualBetweenStructures = "EQUAL_BETWEEN_STRUCTURES",
        ToAspectRatio = "TO_ASPECT_RATIO",
        None = "NONE",
    }
);
crate::elk::core::util::java_enum_json!(WhiteSpaceEliminationStrategy);
