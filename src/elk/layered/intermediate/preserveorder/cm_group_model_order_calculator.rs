//! `CMGroupModelOrderCalculator`.

use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::options::GroupOrderStrategy;
use crate::elk::layered::props::{
    ConsiderModelOrderGroupModelOrderCmEnforcedGroupOrders,
    ConsiderModelOrderGroupModelOrderCmGroupOrderStrategy,
    ConsiderModelOrderGroupModelOrderCrossingMinimizationId, ModelOrder, Props,
};

/// `calculateModelOrderOrGroupModelOrder(element, other, parent, offset)`.
pub(crate) fn calculate_model_order_or_group_model_order(
    element: &Props,
    other: &Props,
    a: &Arena,
    parent: GraphId,
    offset: i32,
) -> i32 {
    let gp = &a[parent].props;
    let enforce = gp.get::<ConsiderModelOrderGroupModelOrderCmGroupOrderStrategy>()
        == GroupOrderStrategy::Enforced;
    let Some(mo) = element.get::<ModelOrder>() else {
        return -1;
    };
    if enforce {
        let enforced = gp
            .get_ref::<ConsiderModelOrderGroupModelOrderCmEnforcedGroupOrders>()
            .cloned()
            .unwrap_or_default();
        let eid = element.get::<ConsiderModelOrderGroupModelOrderCrossingMinimizationId>();
        let oid = other.get::<ConsiderModelOrderGroupModelOrderCrossingMinimizationId>();
        if enforced.contains(&eid) && enforced.contains(&oid) {
            return offset.wrapping_mul(eid).wrapping_add(mo);
        }
    }
    mo
}
