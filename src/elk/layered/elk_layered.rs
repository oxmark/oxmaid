//! `ElkLayered`: the layered algorithm's driver. It configures each graph,
//! splits it into components (`doLayout`) or walks the hierarchy
//! (`doCompoundLayout`), runs the processors and puts the result together.

use super::components::components_processor::ComponentsProcessor;
use super::graph::{Arena, GraphId};
use super::graph_configurator::{prepare_graph_for_layout, LayoutProcessor};
use super::options::*;
use super::processors::Processor;
use super::props::*;
use super::transform::node_label_and_size_calculator::{get_stored, DEFAULT_MIN_SIZE};
use crate::elk::math::KVector;

/// A test controller: called before each processor with the graph it runs
/// on and whether that graph is a root graph (`notifyProcessorReady`).
pub(crate) type ProcessorObserver<'o> = dyn FnMut(&Arena, GraphId, LayoutProcessor, bool) + 'o;

/// `ElkLayered`.
#[derive(Default)]
pub(crate) struct ElkLayered<'o> {
    pub(crate) components_processor: ComponentsProcessor,
    /// The test controller (`setTestController`).
    pub(crate) test_controller: Option<Box<ProcessorObserver<'o>>>,
}

impl<'o> ElkLayered<'o> {
    /// `doLayout(lgraph, monitor)`.
    pub(crate) fn do_layout(&mut self, a: &mut Arena, lgraph: GraphId) {
        let algorithm = prepare_graph_for_layout(a, lgraph);
        let mut components = self.components_processor.split(a, lgraph);
        // The components share the graph's `Random` object in Java.
        for i in 0..components.len() {
            if i > 0 {
                let random = a[components[i - 1]].props.get::<Random>();
                a[components[i]].props.set::<Random>(random);
            }
            self.layout(a, components[i], &algorithm);
        }
        if let Some(&last) = components.last() {
            let random = a[last].props.get::<Random>();
            a[lgraph].props.set::<Random>(random);
        }
        self.components_processor
            .combine(a, &mut components, lgraph);
        resize_graph(a, lgraph);
    }

    /// `doCompoundLayout(lgraph, monitor)`.
    pub(crate) fn do_compound_layout(&mut self, a: &mut Arena, lgraph: GraphId) {
        let pre = LayoutProcessor::Run(Processor::CompoundGraphPreprocessor);
        self.notify_processor_ready(a, lgraph, pre);
        pre.run(a, lgraph);
        self.hierarchical_layout(a, lgraph);
        let post = LayoutProcessor::Run(Processor::CompoundGraphPostprocessor);
        self.notify_processor_ready(a, lgraph, post);
        post.run(a, lgraph);
    }

    /// `hierarchicalLayout(lgraph, monitor)`.
    fn hierarchical_layout(&mut self, a: &mut Arena, lgraph: GraphId) {
        for (graph, processor) in hierarchical_schedule(a, lgraph) {
            self.notify_processor_ready(a, graph, processor);
            processor.run(a, graph);
        }
    }

    /// `notifyProcessorReady(lgraph, processor)`.
    fn notify_processor_ready(&mut self, a: &Arena, g: GraphId, p: LayoutProcessor) {
        if let Some(tc) = self.test_controller.as_mut() {
            tc(a, g, p, a[g].parent.is_none());
        }
    }

    /// `layout(lgraph, monitor)`: runs the processors on one component.
    fn layout(&mut self, a: &mut Arena, lgraph: GraphId, algorithm: &[LayoutProcessor]) {
        for &processor in algorithm {
            self.notify_processor_ready(a, lgraph, processor);
            processor.run(a, lgraph);
        }
        move_layer_nodes_to_layerless(a, lgraph);
    }
}

/// The end of `layout(lgraph)`: puts the nodes of all layers back into the
/// layerless nodes and removes the layers.
pub(crate) fn move_layer_nodes_to_layerless(a: &mut Arena, lgraph: GraphId) {
    for layer in a[lgraph].layers.clone() {
        let nodes = std::mem::take(&mut a[layer].nodes);
        a[lgraph].layerless.extend(nodes);
    }
    for n in a[lgraph].layerless.clone() {
        a[n].layer = None;
        // `LNode.setLayer(null)` leaves the graph unset in Java: the node
        // keeps the graph its layer belonged to.
        if a[n].graph.is_none() {
            a[n].graph = Some(lgraph);
        }
    }
    a[lgraph].layers.clear();
}

/// Prepares every graph of the hierarchy below `lgraph` (bottom up) and
/// returns the order in which `hierarchicalLayout` runs their processors.
/// Processors do not change the set of graphs or their processor lists, so
/// the order can be computed up front.
pub(crate) fn hierarchical_schedule(
    a: &mut Arena,
    lgraph: GraphId,
) -> Vec<(GraphId, LayoutProcessor)> {
    let graphs = collect_all_graphs_bottom_up(a, lgraph);
    review_and_correct_hierarchical_processors(a, lgraph, &graphs);
    let mut graphs_and_algorithms: Vec<(GraphId, Vec<LayoutProcessor>, usize)> = Vec::new();
    for &g in &graphs {
        let processors = prepare_graph_for_layout(a, g);
        graphs_and_algorithms.push((g, processors, 0));
    }
    let mut schedule = Vec::new();
    // `getProcessorsForRootGraph`: the last graph's iterator.
    let root = graphs_and_algorithms.len() - 1;
    while graphs_and_algorithms[root].2 < graphs_and_algorithms[root].1.len() {
        for (graph, processors, next) in graphs_and_algorithms.iter_mut() {
            while *next < processors.len() {
                let processor = processors[*next];
                *next += 1;
                if !processor.is_hierarchy_aware() {
                    schedule.push((*graph, processor));
                } else if a[*graph].parent.is_none() {
                    schedule.push((*graph, processor));
                    break;
                } else {
                    break;
                }
            }
        }
    }
    schedule
}

/// `collectAllGraphsBottomUp(root)`.
fn collect_all_graphs_bottom_up(a: &Arena, root: GraphId) -> Vec<GraphId> {
    // `ArrayDeque.push` adds at the front.
    let mut collected = std::collections::VecDeque::new();
    let mut continue_searching = std::collections::VecDeque::new();
    collected.push_front(root);
    continue_searching.push_front(root);
    while let Some(next) = continue_searching.pop_front() {
        for &n in &a[next].layerless {
            if let Some(nested) = a[n].nested {
                collected.push_front(nested);
                continue_searching.push_front(nested);
            }
        }
    }
    collected.into_iter().collect()
}

/// `reviewAndCorrectHierarchicalProcessors(root, graphs)`.
fn review_and_correct_hierarchical_processors(a: &mut Arena, root: GraphId, graphs: &[GraphId]) {
    let parent_cms = a[root].props.get::<CrossingMinimizationStrategyProp>();
    for &child in graphs {
        let child_cms = a[child].props.get::<CrossingMinimizationStrategyProp>();
        if child_cms != parent_cms {
            panic!(
                "The hierarchy aware processor {} in child node is only allowed if the root node \
                 specifies the same hierarchical processor.",
                child_cms.name()
            );
        }
    }
    let root_type = a[root]
        .props
        .get::<CrossingMinimizationGreedySwitchHierarchicalType>();
    for &g in graphs {
        a[g].props
            .set::<CrossingMinimizationGreedySwitchHierarchicalType>(root_type);
    }
}

/// `resizeGraph(lgraph)`.
pub(crate) fn resize_graph(a: &mut Arena, lgraph: GraphId) {
    let size_constraint = get_stored::<NodeSizeConstraints>(&mut a[lgraph].props);
    let size_options = get_stored::<NodeSizeOptions>(&mut a[lgraph].props);
    let calculated_size = a.graph_actual_size(lgraph);
    let mut adjusted_size = calculated_size;
    if size_constraint.contains(SizeConstraint::MinimumSize) {
        let min_size = a[lgraph].props.get_mut::<NodeSizeMinimum>();
        if size_options.contains(SizeOptions::DefaultMinimumSize) {
            if min_size.x <= 0.0 {
                min_size.x = DEFAULT_MIN_SIZE;
            }
            if min_size.y <= 0.0 {
                min_size.y = DEFAULT_MIN_SIZE;
            }
        }
        adjusted_size.x = calculated_size.x.max(min_size.x);
        adjusted_size.y = calculated_size.y.max(min_size.y);
    }
    if !a[lgraph].props.get::<NodeSizeFixedGraphSize>() {
        resize_graph_no_really_i_mean_it(a, lgraph, calculated_size, adjusted_size);
    }
}

/// `resizeGraphNoReallyIMeanIt(lgraph, oldSize, newSize)`.
fn resize_graph_no_really_i_mean_it(
    a: &mut Arena,
    lgraph: GraphId,
    old_size: KVector,
    new_size: KVector,
) {
    let content_alignment = get_stored::<ContentAlignmentProp>(&mut a[lgraph].props);
    if new_size.x > old_size.x {
        if content_alignment.contains(ContentAlignment::HCenter) {
            a[lgraph].offset.x += (new_size.x - old_size.x) / 2.0;
        } else if content_alignment.contains(ContentAlignment::HRight) {
            a[lgraph].offset.x += new_size.x - old_size.x;
        }
    }
    if new_size.y > old_size.y {
        if content_alignment.contains(ContentAlignment::VCenter) {
            a[lgraph].offset.y += (new_size.y - old_size.y) / 2.0;
        } else if content_alignment.contains(ContentAlignment::VBottom) {
            a[lgraph].offset.y += new_size.y - old_size.y;
        }
    }
    if get_stored::<GraphPropertiesProp>(&mut a[lgraph].props)
        .contains(GraphProperties::ExternalPorts)
        && (new_size.x > old_size.x || new_size.y > old_size.y)
    {
        for n in a[lgraph].layerless.clone() {
            if a[n].ty == NodeType::ExternalPort {
                let ext_port_side = a[n].props.get::<ExtPortSide>();
                if ext_port_side == PortSide::East {
                    a[n].pos.x += new_size.x - old_size.x;
                } else if ext_port_side == PortSide::South {
                    a[n].pos.y += new_size.y - old_size.y;
                }
            }
        }
    }
    let l_padding = a[lgraph].padding;
    a[lgraph].size.x = new_size.x - l_padding.left - l_padding.right;
    a[lgraph].size.y = new_size.y - l_padding.top - l_padding.bottom;
}
