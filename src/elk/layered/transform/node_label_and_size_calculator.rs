//! The parts of `org.eclipse.elk.alg.common.nodespacing.NodeLabelAndSizeCalculator`
//! that `ElkGraphImporter` runs on [`ElkGraph`] nodes (through
//! `ElkGraphAdapters`): `computeInsideNodeLabelPadding` and the minimum size
//! computed by `process(graph, node, false, true)`.
//!
//! Supported: inside node labels (any of the nine inside locations), size
//! constraints `NODE_LABELS` and `MINIMUM_SIZE` with the size options. Not
//! supported (panics): nodes with ports, `PORTS`/`PORT_LABELS` constraints and
//! outside node labels when node labels constrain the size. Mermaid never
//! produces these for compound nodes.
//!
//! Like Java, reading an unset property whose default is a mutable object
//! (enum sets, vectors, paddings) stores that default on the element.

#![allow(clippy::needless_range_loop)]

use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::options::*;
use crate::elk::layered::props::*;
use crate::elk::math::{KVector, Spacing};

/// `getProperty` on a property holder for a property whose default is a
/// `Cloneable` object: Java stores the default on first read.
pub(crate) fn get_stored<P: Prop>(props: &mut Props) -> P::T {
    props.get_mut::<P>().clone()
}

/// `ElkUtil.DEFAULT_MIN_WIDTH` / `DEFAULT_MIN_HEIGHT`.
pub(crate) const DEFAULT_MIN_SIZE: f64 = 20.0;

/// `ContainerArea`: BEGIN, CENTER, END.
const AREAS: usize = 3;

/// A `LabelCell` of the inside node label grid.
#[derive(Clone, Copy, Default)]
struct LabelCell {
    content: KVector,
    count: usize,
    contributes_w: bool,
    contributes_h: bool,
}

impl LabelCell {
    /// `LabelCell.addLabel`.
    fn add_label(&mut self, size: KVector, gap: f64, horizontal_layout_mode: bool) {
        self.count += 1;
        if horizontal_layout_mode {
            self.content.x = self.content.x.max(size.x);
            self.content.y += size.y;
            if self.count > 1 {
                self.content.y += gap;
            }
        } else {
            self.content.x += size.x;
            self.content.y = self.content.y.max(size.y);
            if self.count > 1 {
                self.content.x += gap;
            }
        }
    }
}

/// `GridContainerCell` holding the inside node label cells.
struct Grid {
    cells: [[Option<LabelCell>; AREAS]; AREAS],
    padding: Spacing,
    gap: f64,
    tabular: bool,
    symmetrical: bool,
    center_min: Option<KVector>,
    only_center: bool,
    contributes_w: bool,
    contributes_h: bool,
}

fn min_width_of_cell(c: &Option<LabelCell>, respect: bool) -> f64 {
    match c {
        Some(c) if !respect || c.contributes_w => c.content.x,
        _ => 0.0,
    }
}

fn min_height_of_cell(c: &Option<LabelCell>, respect: bool) -> f64 {
    match c {
        Some(c) if !respect || c.contributes_h => c.content.y,
        _ => 0.0,
    }
}

impl Grid {
    fn sum_with_gaps(&self, values: [f64; 3]) -> f64 {
        let mut sum = 0.0;
        let mut active = 0;
        for v in values {
            if v > 0.0 {
                sum += v;
                active += 1;
            }
        }
        if active > 1 {
            sum += self.gap * (active - 1) as f64;
        }
        sum
    }

    fn min_width_of_column(&self, col: usize, row: Option<usize>) -> f64 {
        let mut w = 0.0f64;
        match row {
            None => {
                for r in 0..AREAS {
                    w = w.max(min_width_of_cell(&self.cells[r][col], true));
                }
            }
            Some(r) => w = min_width_of_cell(&self.cells[r][col], true),
        }
        if col == 1 {
            if let Some(m) = self.center_min {
                w = w.max(m.x);
            }
        }
        w
    }

    fn min_column_widths(&self, row: Option<usize>) -> [f64; 3] {
        let mut w = [
            self.min_width_of_column(0, row),
            self.min_width_of_column(1, row),
            self.min_width_of_column(2, row),
        ];
        if self.symmetrical {
            w[0] = w[0].max(w[2]);
            w[2] = w[0];
        }
        w
    }

    fn min_row_heights(&self) -> [f64; 3] {
        let mut h = [0.0f64; 3];
        for (r, hr) in h.iter_mut().enumerate() {
            for c in 0..AREAS {
                *hr = hr.max(min_height_of_cell(&self.cells[r][c], true));
            }
            if r == 1 {
                if let Some(m) = self.center_min {
                    *hr = hr.max(m.y);
                }
            }
        }
        if self.symmetrical {
            h[0] = h[0].max(h[2]);
            h[2] = h[0];
        }
        h
    }

    /// `GridContainerCell.getMinimumWidth`.
    fn minimum_width(&self) -> f64 {
        let mut width = 0.0f64;
        if self.only_center {
            if let Some(m) = self.center_min {
                width = m.x;
            } else if let Some(c) = &self.cells[1][1] {
                width = c.content.x;
            }
        } else if self.tabular {
            width = self.sum_with_gaps(self.min_column_widths(None));
        } else {
            for r in 0..AREAS {
                width = width.max(self.sum_with_gaps(self.min_column_widths(Some(r))));
            }
        }
        if width > 0.0 {
            width + self.padding.left + self.padding.right
        } else {
            0.0
        }
    }

    /// `GridContainerCell.getMinimumHeight`.
    fn minimum_height(&self) -> f64 {
        let mut height = 0.0;
        if self.only_center {
            if let Some(m) = self.center_min {
                height = m.y;
            } else if let Some(c) = &self.cells[1][1] {
                height = c.content.y;
            }
        } else {
            height = self.sum_with_gaps(self.min_row_heights());
        }
        if height > 0.0 {
            height + self.padding.top + self.padding.bottom
        } else {
            0.0
        }
    }
}

/// `NodeLabelLocation.fromNodeLabelPlacement`, for the inside locations:
/// the grid (row, column), or `None` for `UNDEFINED` and outside locations.
fn inside_location(p: EnumSet<NodeLabelPlacement>) -> Option<(usize, usize)> {
    use NodeLabelPlacement as P;
    let mut base = p;
    base.remove(P::HPriority);
    if !base.contains(P::Inside) || base.contains(P::Outside) || base.len() != 3 {
        return None;
    }
    let row = if base.contains(P::VTop) {
        0
    } else if base.contains(P::VCenter) {
        1
    } else if base.contains(P::VBottom) {
        2
    } else {
        return None;
    };
    let col = if base.contains(P::HLeft) {
        0
    } else if base.contains(P::HCenter) {
        1
    } else if base.contains(P::HRight) {
        2
    } else {
        return None;
    };
    // Only H_CENTER/V_CENTER combinations and corners accept H_PRIORITY;
    // all inside locations list a variant with it.
    Some((row, col))
}

/// The node-level settings `NodeContext` reads.
struct NodeContext {
    node_size: KVector,
    size_constraints: EnumSet<SizeConstraint>,
    size_options: EnumSet<SizeOptions>,
    node_label_placement: EnumSet<NodeLabelPlacement>,
    node_labels_padding: Spacing,
    label_label_spacing: f64,
    label_cell_spacing: f64,
    grid: Grid,
    /// Whether the middle row of the node container contributes to the
    /// minimum width and height.
    middle_row_w: bool,
    middle_row_h: bool,
}

/// `IndividualSpacings.getIndividualOrInherited(NodeAdapter, property)`: the
/// value of the node's parent, or the default for the root.
fn inherited<P: Prop>(g: &mut ElkGraph, node: ElkIndex, cloneable: bool) -> P::T {
    match g.nodes[node as usize].parent {
        Some(p) => {
            let props = &mut g.nodes[p as usize].props;
            if cloneable {
                get_stored::<P>(props)
            } else {
                props.get::<P>()
            }
        }
        None => P::default(),
    }
}

impl NodeContext {
    /// `new NodeContext(graph, node)`.
    fn new(g: &mut ElkGraph, node: ElkIndex) -> NodeContext {
        let n = &mut g.nodes[node as usize];
        let node_size = KVector::new(n.width, n.height);
        let _topdown = n.props.get::<TopdownLayout>();
        if n.children.is_empty() {
            let _ = n.props.get::<InsideSelfLoopsActivate>();
        }
        let size_constraints = get_stored::<NodeSizeConstraints>(&mut n.props);
        let size_options = get_stored::<NodeSizeOptions>(&mut n.props);
        let _pc = n.props.get::<PortConstraintsProp>();
        let _plp = get_stored::<PortLabelsPlacement>(&mut n.props);
        let _group = n.props.get::<PortLabelsTreatAsGroup>();
        let node_label_placement = get_stored::<NodeLabelsPlacement>(&mut n.props);
        let node_labels_padding = inherited::<NodeLabelsPadding>(g, node, true);
        let _label_node = inherited::<SpacingLabelNode>(g, node, false);
        let label_label_spacing = inherited::<SpacingLabelLabel>(g, node, false);
        let _port_port = inherited::<SpacingPortPort>(g, node, false);
        let _lph = inherited::<SpacingLabelPortHorizontal>(g, node, false);
        let _lpv = inherited::<SpacingLabelPortVertical>(g, node, false);
        let _surrounding = inherited::<SpacingPortsSurrounding>(g, node, true);
        let label_cell_spacing = 2.0 * label_label_spacing;
        NodeContext {
            node_size,
            size_constraints,
            size_options,
            node_label_placement,
            node_labels_padding,
            label_label_spacing,
            label_cell_spacing,
            grid: Grid {
                cells: [[None; AREAS]; AREAS],
                padding: Spacing::default(),
                gap: 0.0,
                tabular: false,
                symmetrical: true,
                center_min: None,
                only_center: false,
                contributes_w: false,
                contributes_h: false,
            },
            middle_row_w: false,
            middle_row_h: false,
        }
    }

    /// `NodeLabelCellCreator.createNodeLabelCells`.
    fn create_node_label_cells(
        &mut self,
        g: &ElkGraph,
        node: ElkIndex,
        only_inside: bool,
        horizontal_layout_mode: bool,
    ) {
        let symmetry = !self.size_options.contains(SizeOptions::Asymmetrical);
        let tabular = self
            .size_options
            .contains(SizeOptions::ForceTabularNodeLabels);
        self.grid.tabular = tabular;
        self.grid.symmetrical = symmetry;
        self.grid.gap = self.label_cell_spacing;
        self.grid.padding = self.node_labels_padding;
        for &l in &g.nodes[node as usize].labels {
            let label = &g.labels[l as usize];
            let placement = label
                .props
                .get_ref::<NodeLabelsPlacement>()
                .copied()
                .unwrap_or(self.node_label_placement);
            match inside_location(placement) {
                Some((r, c)) => {
                    let cell = self.grid.cells[r][c].get_or_insert_with(LabelCell::default);
                    cell.add_label(
                        KVector::new(label.width, label.height),
                        self.label_label_spacing,
                        horizontal_layout_mode,
                    );
                }
                None => {
                    if !only_inside && !placement.is_empty() {
                        panic!("ElkGraphImporter: outside node labels are not supported");
                    }
                }
            }
        }
    }

    /// `CellSystemConfigurator.configureCellSystemSizeContributions`.
    fn configure_cell_system_size_contributions(&mut self) {
        let sc = self.size_constraints;
        if sc.is_empty() {
            return;
        }
        if sc.contains(SizeConstraint::Ports) {
            panic!(
                "ElkGraphImporter: the PORTS size constraint on compound nodes is not supported"
            );
        }
        if sc.contains(SizeConstraint::NodeLabels) {
            self.grid.contributes_h = true;
            self.grid.contributes_w = true;
            self.middle_row_h = true;
            self.middle_row_w = true;
            for row in self.grid.cells.iter_mut() {
                for c in row.iter_mut().flatten() {
                    c.contributes_h = true;
                    c.contributes_w = true;
                }
            }
        }
        if sc.contains(SizeConstraint::MinimumSize)
            && self
                .size_options
                .contains(SizeOptions::MinimumSizeAccountsForPadding)
        {
            self.middle_row_h = true;
            if !self.grid.contributes_h {
                self.grid.contributes_h = true;
                self.grid.contributes_w = true;
                self.grid.only_center = true;
            }
        }
    }

    fn are_size_constraints_fixed(&self) -> bool {
        self.size_constraints.is_empty()
            || self.size_constraints == EnumSet::of(&[SizeConstraint::PortLabels])
    }

    /// `NodeLabelAndSizeUtilities.getMinimumNodeOrClientAreaSize`.
    fn minimum_node_or_client_area_size(&self, g: &mut ElkGraph, node: ElkIndex) -> KVector {
        let mut min = get_stored::<NodeSizeMinimum>(&mut g.nodes[node as usize].props);
        if self.size_options.contains(SizeOptions::DefaultMinimumSize) {
            if min.x <= 0.0 {
                min.x = DEFAULT_MIN_SIZE;
            }
            if min.y <= 0.0 {
                min.y = DEFAULT_MIN_SIZE;
            }
        }
        min
    }

    /// `NodeLabelAndSizeUtilities.getMinimumNodeSize`.
    fn minimum_node_size(&self, g: &mut ElkGraph, node: ElkIndex) -> Option<KVector> {
        if self.size_constraints.contains(SizeConstraint::MinimumSize)
            && !self
                .size_options
                .contains(SizeOptions::MinimumSizeAccountsForPadding)
        {
            return Some(self.minimum_node_or_client_area_size(g, node));
        }
        None
    }

    /// The node container's minimum width: its middle row, made of the label grid.
    fn container_min_width(&self) -> f64 {
        if !self.middle_row_w {
            return 0.0;
        }
        if self.grid.contributes_w {
            self.grid.minimum_width()
        } else {
            0.0
        }
    }

    fn container_min_height(&self) -> f64 {
        if !self.middle_row_h {
            return 0.0;
        }
        if self.grid.contributes_h {
            self.grid.minimum_height()
        } else {
            0.0
        }
    }
}

/// `NodeLabelAndSizeCalculator.computeInsideNodeLabelPadding(graph, node, direction)`.
pub(crate) fn compute_inside_node_label_padding(
    g: &mut ElkGraph,
    node: ElkIndex,
    direction: Direction,
) -> Spacing {
    let mut cx = NodeContext::new(g, node);
    cx.create_node_label_cells(g, node, true, !direction.is_vertical());
    let grid = &cx.grid;
    let mut padding = Spacing::default();
    let h = |c: &Option<LabelCell>| c.map(|c| c.content.y);
    let w = |c: &Option<LabelCell>| c.map(|c| c.content.x);
    for col in 0..AREAS {
        if let Some(v) = h(&grid.cells[0][col]) {
            padding.top = padding.top.max(v);
        }
    }
    for col in 0..AREAS {
        if let Some(v) = h(&grid.cells[2][col]) {
            padding.bottom = padding.bottom.max(v);
        }
    }
    for row in 0..AREAS {
        if let Some(v) = w(&grid.cells[row][0]) {
            padding.left = padding.left.max(v);
        }
    }
    for row in 0..AREAS {
        if let Some(v) = w(&grid.cells[row][2]) {
            padding.right = padding.right.max(v);
        }
    }
    if padding.top > 0.0 {
        padding.top += grid.padding.top;
        padding.top += grid.gap;
    }
    if padding.bottom > 0.0 {
        padding.bottom += grid.padding.bottom;
        padding.bottom += grid.gap;
    }
    if padding.left > 0.0 {
        padding.left += grid.padding.left;
        padding.left += grid.gap;
    }
    if padding.right > 0.0 {
        padding.right += grid.padding.right;
        padding.right += grid.gap;
    }
    padding
}

/// `NodeLabelAndSizeCalculator.process(adapt(parent), adaptSingleNode(node),
/// false, true)`: the node's minimum size.
pub(crate) fn compute_minimum_size(g: &mut ElkGraph, node: ElkIndex) -> KVector {
    if !g.nodes[node as usize].ports.is_empty() {
        panic!("ElkGraphImporter: ports on compound nodes with size constraints are not supported");
    }
    let mut cx = NodeContext::new(g, node);
    let parent = g.nodes[node as usize].parent.expect("node with a parent");
    let mut horizontal = true;
    if g.nodes[parent as usize].props.has::<DirectionProp>() {
        let d = g.nodes[parent as usize].props.get::<DirectionProp>();
        horizontal = d == Direction::Undefined || d.is_horizontal();
    }
    cx.create_node_label_cells(g, node, false, horizontal);
    // setupMinimumClientAreaSize
    if cx.size_constraints.contains(SizeConstraint::MinimumSize)
        && cx
            .size_options
            .contains(SizeOptions::MinimumSizeAccountsForPadding)
    {
        let min = cx.minimum_node_or_client_area_size(g, node);
        cx.grid.center_min = Some(min);
    }
    cx.configure_cell_system_size_contributions();
    let fixed_graph_size = g.nodes[parent as usize]
        .props
        .get::<NodeSizeFixedGraphSize>();
    // setNodeWidth
    let width = if cx.are_size_constraints_fixed() {
        cx.node_size.x
    } else {
        let mut w = cx.container_min_width();
        if let Some(m) = cx.minimum_node_size(g, node) {
            w = w.max(m.x);
        }
        w
    };
    cx.node_size.x = if fixed_graph_size {
        cx.node_size.x.max(width)
    } else {
        width
    };
    // setNodeHeight
    let height = if cx.are_size_constraints_fixed() {
        cx.node_size.y
    } else {
        let mut h = cx.container_min_height();
        if let Some(m) = cx.minimum_node_size(g, node) {
            h = h.max(m.y);
        }
        h
    };
    cx.node_size.y = if fixed_graph_size {
        cx.node_size.y.max(height)
    } else {
        height
    };
    cx.node_size
}
