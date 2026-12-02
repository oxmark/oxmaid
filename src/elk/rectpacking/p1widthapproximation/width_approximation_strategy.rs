//! `WidthApproximationStrategy`: the phase 1 implementations.

use crate::elk::layered::options::{java_enum, JavaEnum};

java_enum!(
    /// `WidthApproximationStrategy`.
    WidthApproximationStrategy {
        Greedy = "GREEDY",
        TargetWidth = "TARGET_WIDTH",
    }
);
crate::elk::core::util::java_enum_json!(WidthApproximationStrategy);
