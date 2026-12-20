//! `direction/`: the post-processing passes over routed edges.

pub(crate) mod aligned;
pub(crate) mod crossing_index;
pub(crate) mod detour;
pub(crate) mod edge_end_crop;
pub(crate) mod endpoint_clip;
pub(crate) mod geometry;
pub(crate) mod label_anchoring;
pub(crate) mod lane_containment;
pub(crate) mod lr_transform;
pub(crate) mod materialized;
pub(crate) mod shared_track;
pub(crate) mod sibling;
pub(crate) mod spikes;
pub(crate) mod terminal_geometry;
pub(crate) mod terminal_stub;
