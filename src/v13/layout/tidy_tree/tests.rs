//! Replays the tidy-tree engine calls recorded from Mermaid 13.0.0
//! (`tools/conformance/v13-layout/record-plugins.sh`), bit for bit.

use super::tidy_tree;
use crate::v13::core::layout::replay::{graph_of, model_text, replay};
use crate::v13::layout::elk::tests::value_of;

#[test]
fn tidy_replays_bit_exact() {
    replay("tidy", |j| {
        let graph = graph_of(j.get("graph").expect("graph"));
        let orientation = j.opt("orientation").map(value_of);
        model_text(tidy_tree(&graph, orientation.as_ref(), &mut Vec::new()))
    });
}
