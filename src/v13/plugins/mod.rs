//! First-party extension plugins (`packages/plugin-*`): the ones `mermaid-max` registers and
//! that change what the oracle draws without a browser.

pub(crate) mod hand_drawn;
pub(crate) mod jsnum;
#[cfg(feature = "math")]
pub(crate) mod math;
#[cfg(not(feature = "math"))]
#[path = "math/off.rs"]
pub(crate) mod math;
