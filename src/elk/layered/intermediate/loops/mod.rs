//! `org.eclipse.elk.alg.layered.intermediate.loops`: the self loop data
//! structures. A [`SelfLoopHolder`](self_loop_holder::SelfLoopHolder) owns all
//! self loop objects of a node in arenas; the Java object references between
//! them are indices into those arenas.

pub(crate) mod ordering;
pub(crate) mod routing;
pub(crate) mod self_hyper_loop;
pub(crate) mod self_hyper_loop_labels;
pub(crate) mod self_loop_edge;
pub(crate) mod self_loop_holder;
pub(crate) mod self_loop_port;
pub(crate) mod self_loop_type;
