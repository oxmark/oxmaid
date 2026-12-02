//! Parts of ELK's `org.eclipse.elk.alg.common` and `org.eclipse.elk.core`
//! packages that ELK Layered relies on.

// The code follows the Java sources closely, which some lints dislike.
#![allow(
    dead_code,
    clippy::collapsible_match,
    clippy::explicit_counter_loop,
    clippy::field_reassign_with_default,
    clippy::needless_late_init,
    clippy::needless_range_loop
)]

pub(crate) mod nodespacing;
pub(crate) mod overlaps;
pub(crate) mod util;
