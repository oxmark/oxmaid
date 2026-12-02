//! `EndLabelPostprocessor`: applies the end label cells computed by the
//! `EndLabelPreprocessor` once the nodes are placed.

use super::end_label_preprocessor::EndLabels;
use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::options::NodeType;

/// `EndLabelPostprocessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    for node in a.layered_nodes(g) {
        let ty = a[node].ty;
        if !((ty == NodeType::Normal || ty == NodeType::ExternalPort)
            && a[node].props.has::<EndLabels>())
        {
            continue;
        }
        let cells = a[node].props.get::<EndLabels>().expect("end labels");
        let pos = a[node].pos;
        for (_, mut cell) in cells {
            cell.cell_rectangle.move_by(pos);
            cell.apply_label_layout(a);
        }
        a[node].props.remove::<EndLabels>();
    }
}
