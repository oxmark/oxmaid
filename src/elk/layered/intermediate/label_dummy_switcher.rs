//! `LabelDummySwitcher`: moves each label dummy to the layer chosen by the
//! center edge label placement strategy, swapping it with a long edge dummy
//! of the same edge.

use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::options::{
    Alignment, CenterEdgeLabelPlacementStrategy, JavaEnum, NodeType,
};
use crate::elk::layered::props::{
    properties, AlignmentProp, EdgeLabelsCenterLabelPlacementStrategy, LongEdgeBeforeLabelDummy,
    RepresentedLabels, Reversed, SpacingEdgeNodeBetweenLayers, SpacingNodeNodeBetweenLayers,
};
use crate::elk::layered::util::find_max_non_dummy_node_width;

properties! {
    /// `LabelDummySwitcher.INCLUDE_LABEL`.
    IncludeLabel: bool = false, "edgelabelcenterednessanalysis.includelabel";
}

/// `CenterEdgeLabelPlacementStrategy.usesLabelSizeInformation()`.
fn uses_label_size_information(s: CenterEdgeLabelPlacementStrategy) -> bool {
    matches!(
        s,
        CenterEdgeLabelPlacementStrategy::WidestLayer
            | CenterEdgeLabelPlacementStrategy::CenterLayer
            | CenterEdgeLabelPlacementStrategy::SpaceEfficientLayer
    )
}

/// `LabelDummyInfo`.
struct LabelDummyInfo {
    label_dummy: NodeId,
    placement_strategy: CenterEdgeLabelPlacementStrategy,
    left_long_edge_dummies: Vec<NodeId>,
    right_long_edge_dummies: Vec<NodeId>,
    leftmost_layer_id: i32,
    rightmost_layer_id: i32,
}

fn layer_id(a: &Arena, n: NodeId) -> i32 {
    a[a[n].layer.expect("layer")].id
}

impl LabelDummyInfo {
    fn new(a: &Arena, label_dummy: NodeId, default: CenterEdgeLabelPlacementStrategy) -> Self {
        let mut left = Vec::new();
        let mut source = label_dummy;
        loop {
            source = a.source_node(a.incoming_edges(source)[0]);
            if a[source].ty == NodeType::LongEdge {
                left.push(source);
            } else {
                break;
            }
        }
        left.reverse();
        let mut right = Vec::new();
        let mut target = label_dummy;
        loop {
            target = a.target_node(a.outgoing_edges(target)[0]);
            if a[target].ty == NodeType::LongEdge {
                right.push(target);
            } else {
                break;
            }
        }
        let leftmost = left
            .first()
            .map_or(layer_id(a, label_dummy), |&n| layer_id(a, n));
        let rightmost = right
            .last()
            .map_or(layer_id(a, label_dummy), |&n| layer_id(a, n));
        let mut strategy = default;
        for &l in a[label_dummy]
            .props
            .get_ref::<RepresentedLabels>()
            .and_then(|v| v.as_ref())
            .expect("represented labels")
        {
            if a[l].props.has::<EdgeLabelsCenterLabelPlacementStrategy>() {
                strategy = a[l].props.get::<EdgeLabelsCenterLabelPlacementStrategy>();
                break;
            }
        }
        LabelDummyInfo {
            label_dummy,
            placement_strategy: strategy,
            left_long_edge_dummies: left,
            right_long_edge_dummies: right,
            leftmost_layer_id: leftmost,
            rightmost_layer_id: rightmost,
        }
    }

    fn total_dummy_count(&self) -> i32 {
        self.rightmost_layer_id - self.leftmost_layer_id + 1
    }

    fn ith_dummy_node(&self, i: usize) -> NodeId {
        let l = self.left_long_edge_dummies.len();
        if i < l {
            self.left_long_edge_dummies[i]
        } else if i == l {
            self.label_dummy
        } else {
            self.right_long_edge_dummies[i - l - 1]
        }
    }
}

struct Switcher {
    layer_widths: Vec<f64>,
}

/// `LabelDummySwitcher.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let default = a[g].props.get::<EdgeLabelsCenterLabelPlacementStrategy>();
    for (i, &l) in a[g].layers.clone().iter().enumerate() {
        a[l].id = i as i32;
    }
    let mut infos: Vec<Vec<LabelDummyInfo>> = CenterEdgeLabelPlacementStrategy::VALUES
        .iter()
        .map(|_| Vec::new())
        .collect();
    for n in a.layered_nodes(g) {
        if a[n].ty == NodeType::Label {
            let info = LabelDummyInfo::new(a, n, default);
            infos[info.placement_strategy.ordinal()].push(info);
        }
    }
    let mut s = Switcher {
        layer_widths: vec![0.0; a[g].layers.len()],
    };
    for &strategy in CenterEdgeLabelPlacementStrategy::VALUES {
        if uses_label_size_information(strategy) && !infos[strategy.ordinal()].is_empty() {
            for l in a[g].layers.clone() {
                s.layer_widths[a[l].id as usize] = find_max_non_dummy_node_width(a, l, false);
            }
            break;
        }
    }
    for &strategy in CenterEdgeLabelPlacementStrategy::VALUES {
        if !uses_label_size_information(strategy) {
            s.process_strategy(a, g, &mut infos[strategy.ordinal()]);
        }
    }
    for &strategy in CenterEdgeLabelPlacementStrategy::VALUES {
        if uses_label_size_information(strategy) {
            s.process_strategy(a, g, &mut infos[strategy.ordinal()]);
        }
    }
}

impl Switcher {
    fn process_strategy(&mut self, a: &mut Arena, g: GraphId, infos: &mut [LabelDummyInfo]) {
        if infos.is_empty() {
            return;
        }
        if infos[0].placement_strategy == CenterEdgeLabelPlacementStrategy::SpaceEfficientLayer {
            self.compute_space_efficient_assignment(a, g, infos);
            return;
        }
        for info in infos.iter() {
            use CenterEdgeLabelPlacementStrategy as S;
            match info.placement_strategy {
                S::CenterLayer => {
                    let t = self.find_center_layer_target_id(a, info);
                    self.assign_layer(a, info, t);
                }
                S::MedianLayer => {
                    let t = info.leftmost_layer_id + (info.total_dummy_count() - 1) / 2;
                    self.assign_layer(a, info, t);
                }
                S::WidestLayer => {
                    let t = self.find_widest_layer_target_id(info);
                    self.assign_layer(a, info, t);
                }
                S::HeadLayer => {
                    set_end_layer_node_alignment(a, info);
                    let t = find_end_layer_target_id(a, info, true);
                    self.assign_layer(a, info, t);
                }
                S::TailLayer => {
                    set_end_layer_node_alignment(a, info);
                    let t = find_end_layer_target_id(a, info, false);
                    self.assign_layer(a, info, t);
                }
                S::SpaceEfficientLayer => {}
            }
            // `updateLongEdgeSourceLabelDummyInfo`.
            let mut n = a.source_node(a.incoming_edges(info.label_dummy)[0]);
            while a[n].ty == NodeType::LongEdge {
                a[n].props.set::<LongEdgeBeforeLabelDummy>(true);
                n = a.source_node(a.incoming_edges(n)[0]);
            }
        }
    }

    fn find_widest_layer_target_id(&self, info: &LabelDummyInfo) -> i32 {
        let mut widest = info.leftmost_layer_id;
        for index in widest + 1..=info.rightmost_layer_id {
            if self.layer_widths[index as usize] > self.layer_widths[widest as usize] {
                widest = index;
            }
        }
        widest
    }

    fn find_center_layer_target_id(&self, a: &Arena, info: &LabelDummyInfo) -> i32 {
        let sums = self.compute_layer_width_sums(a, info);
        let threshold = sums[sums.len() - 1] / 2.0;
        for (i, &s) in sums.iter().enumerate() {
            if s >= threshold {
                return info.leftmost_layer_id + i as i32;
            }
        }
        info.leftmost_layer_id + info.left_long_edge_dummies.len() as i32
    }

    fn compute_layer_width_sums(&self, a: &Arena, info: &LabelDummyInfo) -> Vec<f64> {
        let lg = a.node_graph(info.label_dummy).expect("graph");
        let edge_node = a[lg].props.get::<SpacingEdgeNodeBetweenLayers>() * 2.0;
        let node_node = a[lg].props.get::<SpacingNodeNodeBetweenLayers>();
        let min_space = edge_node.max(node_node);
        let mut sums = vec![0.0; info.total_dummy_count() as usize];
        let mut current = -min_space;
        let mut idx = 0;
        let nodes = info
            .left_long_edge_dummies
            .iter()
            .chain(std::iter::once(&info.label_dummy))
            .chain(info.right_long_edge_dummies.iter());
        for &n in nodes {
            current += self.layer_widths[layer_id(a, n) as usize] + min_space;
            sums[idx] = current;
            idx += 1;
        }
        sums
    }

    fn compute_space_efficient_assignment(
        &mut self,
        a: &mut Arena,
        g: GraphId,
        infos: &[LabelDummyInfo],
    ) {
        let mut non_trivial: Vec<&LabelDummyInfo> = Vec::new();
        for info in infos {
            if info.leftmost_layer_id == info.rightmost_layer_id {
                self.assign_layer(a, info, info.leftmost_layer_id);
            } else if !self.assign_to_wider_layer(a, g, info) {
                non_trivial.push(info);
            }
        }
        if non_trivial.is_empty() {
            return;
        }
        non_trivial.sort_by(|i1, i2| {
            a[i2.label_dummy]
                .size
                .x
                .total_cmp(&a[i1.label_dummy].size.x)
        });
        for i in 0..non_trivial.len() {
            let t = self.find_potentially_widest_layer(a, &non_trivial, i);
            self.assign_layer(a, non_trivial[i], t);
        }
    }

    fn assign_to_wider_layer(&mut self, a: &mut Arena, _g: GraphId, info: &LabelDummyInfo) -> bool {
        let width = a[info.label_dummy].size.x;
        let lg = a.node_graph(info.label_dummy).expect("graph");
        let layers = a[lg].layers
            [info.leftmost_layer_id as usize..=info.rightmost_layer_id as usize]
            .to_vec();
        for l in layers {
            if a[l].size.x >= width {
                let id = a[l].id;
                self.assign_layer(a, info, id);
                return true;
            }
        }
        false
    }

    fn find_potentially_widest_layer(
        &self,
        a: &Arena,
        infos: &[&LabelDummyInfo],
        label_index: usize,
    ) -> i32 {
        let info = infos[label_index];
        let width = a[info.label_dummy].size.x;
        let mut widest_index = info.leftmost_layer_id;
        let mut widest_width = 0.0;
        for layer in info.leftmost_layer_id..=info.rightmost_layer_id {
            if width <= self.layer_widths[layer as usize] {
                return layer;
            }
            let mut potential = self.layer_widths[layer as usize];
            let mut largest: Option<&LabelDummyInfo> = None;
            for cur in &infos[label_index + 1..] {
                if cur.leftmost_layer_id <= layer && cur.rightmost_layer_id >= layer {
                    largest = Some(cur);
                }
            }
            if let Some(l) = largest {
                potential = potential.max(a[l.label_dummy].size.x);
            }
            if potential > widest_width {
                widest_index = layer;
                widest_width = potential;
            }
        }
        widest_index
    }

    fn assign_layer(&mut self, a: &mut Arena, info: &LabelDummyInfo, target: i32) {
        if target != info.leftmost_layer_id + info.left_long_edge_dummies.len() as i32 {
            let other = info.ith_dummy_node((target - info.leftmost_layer_id) as usize);
            swap_nodes(a, info.label_dummy, other);
        }
        let new_id = layer_id(a, info.label_dummy) as usize;
        self.layer_widths[new_id] = self.layer_widths[new_id].max(a[info.label_dummy].size.x);
        let labels = a[info.label_dummy]
            .props
            .get::<RepresentedLabels>()
            .expect("represented labels");
        for l in labels {
            a[l].props.set::<IncludeLabel>(true);
        }
    }
}

fn find_end_layer_target_id(a: &Arena, info: &LabelDummyInfo, head_layer: bool) -> i32 {
    let reversed = is_part_of_reversed_edge(a, info);
    if head_layer != reversed {
        info.rightmost_layer_id
    } else {
        info.leftmost_layer_id
    }
}

fn set_end_layer_node_alignment(a: &mut Arena, info: &LabelDummyInfo) {
    let head = info.placement_strategy == CenterEdgeLabelPlacementStrategy::HeadLayer;
    let reversed = is_part_of_reversed_edge(a, info);
    let al = if head != reversed {
        Alignment::Right
    } else {
        Alignment::Left
    };
    a[info.label_dummy].props.set::<AlignmentProp>(al);
}

fn is_part_of_reversed_edge(a: &Arena, info: &LabelDummyInfo) -> bool {
    let incoming = a.incoming_edges(info.label_dummy)[0];
    let outgoing = a.outgoing_edges(info.label_dummy)[0];
    a[incoming].props.get::<Reversed>() || a[outgoing].props.get::<Reversed>()
}

fn swap_nodes(a: &mut Arena, label_dummy: NodeId, long_edge_dummy: NodeId) {
    let layer1 = a[label_dummy].layer.expect("layer");
    let layer2 = a[long_edge_dummy].layer.expect("layer");
    let pos1 = a.node_index(label_dummy) as usize;
    let pos2 = a.node_index(long_edge_dummy) as usize;
    let first = |a: &Arena, n: NodeId, input: bool| {
        a[n].ports
            .iter()
            .copied()
            .find(|&p| {
                if input {
                    !a[p].incoming.is_empty()
                } else {
                    !a[p].outgoing.is_empty()
                }
            })
            .expect("port")
    };
    let in1 = first(a, label_dummy, true);
    let out1 = first(a, label_dummy, false);
    let in2 = first(a, long_edge_dummy, true);
    let out2 = first(a, long_edge_dummy, false);
    let incoming1 = a[in1].incoming.clone();
    let outgoing1 = a[out1].outgoing.clone();
    let incoming2 = a[in2].incoming.clone();
    let outgoing2 = a[out2].outgoing.clone();
    a.set_layer_at(label_dummy, pos2, Some(layer2));
    for e in incoming2 {
        a.set_target(e, Some(in1));
    }
    for e in outgoing2 {
        a.set_source(e, Some(out1));
    }
    a.set_layer_at(long_edge_dummy, pos1, Some(layer1));
    for e in incoming1 {
        a.set_target(e, Some(in2));
    }
    for e in outgoing1 {
        a.set_source(e, Some(out2));
    }
}
