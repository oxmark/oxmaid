//! `LayeredSpacings` (with `ElkSpacings.AbstractSpacingsBuilder`): derives
//! every spacing option from a base value.

use super::props::*;

/// `DOUBLE_EQ_EPSILON`.
const DOUBLE_EQ_EPSILON: f64 = 10e-5;

/// Sets `P` to `default(P) / default(nodeNode) * base` unless already set.
fn set_scaled<P: Prop<T = f64>>(holder: &mut Props, base: f64) {
    let factor = P::default() / SpacingNodeNode::default();
    if !holder.has::<P>() {
        holder.set::<P>(factor * base);
    }
}

/// `LayeredSpacings.withBaseValue(base).apply(holder)` (no overwrite).
pub(crate) fn apply_base_value(holder: &mut Props, base: f64) {
    // `DoubleMath.fuzzyEquals(base, default, eps)`.
    if (base - SpacingNodeNode::default()).abs() <= DOUBLE_EQ_EPSILON {
        return;
    }
    set_scaled::<SpacingNodeNode>(holder, base);
    set_scaled::<SpacingComponentComponent>(holder, base);
    set_scaled::<SpacingEdgeEdge>(holder, base);
    set_scaled::<SpacingEdgeLabel>(holder, base);
    set_scaled::<SpacingEdgeNode>(holder, base);
    set_scaled::<SpacingLabelLabel>(holder, base);
    set_scaled::<SpacingLabelNode>(holder, base);
    set_scaled::<SpacingLabelPortHorizontal>(holder, base);
    set_scaled::<SpacingLabelPortVertical>(holder, base);
    set_scaled::<SpacingNodeSelfLoop>(holder, base);
    set_scaled::<SpacingPortPort>(holder, base);
    set_scaled::<SpacingEdgeEdgeBetweenLayers>(holder, base);
    set_scaled::<SpacingEdgeNodeBetweenLayers>(holder, base);
    set_scaled::<SpacingNodeNodeBetweenLayers>(holder, base);
}
