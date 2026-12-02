//! `OptimizationGoal`: what the width approximation optimizes.

use crate::elk::layered::options::{java_enum, JavaEnum};

java_enum!(
    /// `OptimizationGoal`.
    #[allow(clippy::enum_variant_names)]
    OptimizationGoal {
        AspectRatioDriven = "ASPECT_RATIO_DRIVEN",
        MaxScaleDriven = "MAX_SCALE_DRIVEN",
        AreaDriven = "AREA_DRIVEN",
    }
);
crate::elk::core::util::java_enum_json!(OptimizationGoal);
