//! The layout options Mermaid hands ELK, read the way elkjs's JSON importer
//! reads them: the option is resolved by its id suffix
//! (`LayoutMetaDataService.getOptionDataBySuffix`) and the value string parsed
//! by the option's type (`LayoutOptionData.parseValue`).
//!
//! Only the options Mermaid can set (ELK Layered, the core and the rectangle
//! packing options of `RECTPACKING_OPTIONS`) are known here.

use crate::elk::layered::options::*;
use crate::elk::layered::props::*;
use crate::elk::math::{KVector, Spacing};
use crate::elk::rectpacking::options::rect_packing_options as rp;
use crate::elk::rectpacking::p1widthapproximation::width_approximation_strategy::WidthApproximationStrategy;
use crate::elk::rectpacking::p3whitespaceelimination::white_space_elimination_strategy::WhiteSpaceEliminationStrategy;

type Setter = fn(&mut Props, &str) -> bool;

fn boolean(s: &str) -> Option<bool> {
    if s.eq_ignore_ascii_case("true") {
        Some(true)
    } else if s.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok()
}

fn enum_value<T: JavaEnum>(s: &str) -> Option<T> {
    T::from_name(s.trim())
}

/// An `EnumSet` as `[A, B C]`.
fn enum_set<T: JavaEnum>(s: &str) -> Option<EnumSet<T>> {
    let mut set = EnumSet::none();
    for part in s
        .split(|c: char| c == '[' || c == ']' || c == ',' || c.is_whitespace())
        .filter(|p| !p.trim().is_empty())
    {
        set.insert(T::from_name(part)?);
    }
    Some(set)
}

fn trim_delims<'a>(s: &'a str, open: &str, close: &str) -> &'a str {
    s.trim_start_matches(|c: char| open.contains(c))
        .trim_end_matches(|c: char| close.contains(c))
}

/// `ElkPadding.parse`/`ElkMargin.parse`: `[top=1,left=2,bottom=3,right=4]`.
pub(crate) fn parse_spacing(s: &str) -> Option<Spacing> {
    let body = trim_delims(s, "([{\"' \t\r\n", ")]}\"' \t\r\n");
    if body.is_empty() || !body.contains('=') {
        return None;
    }
    let mut v = Spacing::new(0.0, 0.0, 0.0, 0.0);
    for token in body.split([',', ';']) {
        let (k, val) = token.split_once('=')?;
        let val: f64 = val.trim().parse().ok()?;
        match k.trim() {
            "top" => v.top = val,
            "right" => v.right = val,
            "bottom" => v.bottom = val,
            "left" => v.left = val,
            _ => {}
        }
    }
    Some(v)
}

/// `KVector.parse`: `(x, y)`.
pub(crate) fn parse_vector(s: &str) -> Option<KVector> {
    let body = trim_delims(s, "([{\"' \t\r\n", ")]}\"' \t\r\n");
    let tokens: Vec<&str> = body.split([',', ';', '\r', '\n']).collect();
    if tokens.len() != 2 {
        return None;
    }
    Some(KVector::new(
        tokens[0].trim().parse().ok()?,
        tokens[1].trim().parse().ok()?,
    ))
}

/// `IndividualSpacings.parse`: `key:value` entries split on `;,;`, each key resolved by id
/// suffix and its value parsed by the option's type; entries that do not parse are left out.
fn individual_spacings(s: &str) -> Option<IndividualSpacings> {
    let mut props = Props::default();
    for entry in s.split(";,;") {
        let parts: Vec<&str> = entry.split(':').collect();
        if parts.len() == 2 {
            set_option(&mut props, parts[0].trim(), parts[1].trim());
        }
    }
    Some(IndividualSpacings(props))
}

macro_rules! setter {
    ($p:ty, $parse:expr) => {
        |props: &mut Props, s: &str| match $parse(s) {
            Some(v) => {
                props.set::<$p>(v);
                true
            }
            None => false,
        }
    };
}

/// The options Mermaid sets, by full id.
const OPTIONS: &[(&str, Setter)] = &[
    (
        "org.eclipse.elk.hierarchyHandling",
        setter!(HierarchyHandlingProp, enum_value::<HierarchyHandling>),
    ),
    (
        "org.eclipse.elk.algorithm",
        setter!(Algorithm, |s: &str| Some(Some(s.to_string()))),
    ),
    (
        "org.eclipse.elk.layered.nodePlacement.strategy",
        setter!(
            NodePlacementStrategyProp,
            enum_value::<NodePlacementStrategy>
        ),
    ),
    (
        "org.eclipse.elk.layered.nodePlacement.bk.fixedAlignment",
        setter!(NodePlacementBkFixedAlignment, enum_value::<FixedAlignment>),
    ),
    (
        "org.eclipse.elk.layered.mergeEdges",
        setter!(MergeEdges, boolean),
    ),
    (
        "org.eclipse.elk.direction",
        setter!(DirectionProp, enum_value::<Direction>),
    ),
    (
        "org.eclipse.elk.layered.spacing.baseValue",
        setter!(SpacingBaseValue, |s: &str| number(s).map(Some)),
    ),
    (
        "org.eclipse.elk.layered.crossingMinimization.forceNodeModelOrder",
        setter!(CrossingMinimizationForceNodeModelOrder, boolean),
    ),
    (
        "org.eclipse.elk.layered.considerModelOrder.strategy",
        setter!(ConsiderModelOrderStrategy, enum_value::<OrderingStrategy>),
    ),
    (
        "org.eclipse.elk.layered.unnecessaryBendpoints",
        setter!(UnnecessaryBendpoints, boolean),
    ),
    (
        "org.eclipse.elk.layered.cycleBreaking.strategy",
        setter!(
            CycleBreakingStrategyProp,
            enum_value::<CycleBreakingStrategy>
        ),
    ),
    (
        "org.eclipse.elk.layered.layering.strategy",
        setter!(LayeringStrategyProp, enum_value::<LayeringStrategy>),
    ),
    (
        "org.eclipse.elk.layered.layering.coffmanGraham.layerBound",
        setter!(LayeringCoffmanGrahamLayerBound, |s: &str| number(s)
            .map(|v| v as i32)),
    ),
    (
        "org.eclipse.elk.layered.wrapping.multiEdge.improveCuts",
        setter!(WrappingMultiEdgeImproveCuts, boolean),
    ),
    (
        "org.eclipse.elk.layered.wrapping.multiEdge.improveWrappedEdges",
        setter!(WrappingMultiEdgeImproveWrappedEdges, boolean),
    ),
    (
        "org.eclipse.elk.layered.edgeRouting.selfLoopDistribution",
        setter!(
            EdgeRoutingSelfLoopDistribution,
            enum_value::<SelfLoopDistributionStrategy>
        ),
    ),
    (
        "org.eclipse.elk.layered.mergeHierarchyEdges",
        setter!(MergeHierarchyEdges, boolean),
    ),
    (
        "org.eclipse.elk.spacing.portsSurrounding",
        setter!(SpacingPortsSurrounding, parse_spacing),
    ),
    (
        "org.eclipse.elk.layered.spacing.edgeNodeBetweenLayers",
        setter!(SpacingEdgeNodeBetweenLayers, number),
    ),
    (
        "org.eclipse.elk.spacing.edgeEdge",
        setter!(SpacingEdgeEdge, number),
    ),
    (
        "org.eclipse.elk.spacing.nodeNode",
        setter!(SpacingNodeNode, number),
    ),
    ("org.eclipse.elk.padding", setter!(Padding, parse_spacing)),
    (
        "org.eclipse.elk.nodeLabels.placement",
        setter!(NodeLabelsPlacement, enum_set::<NodeLabelPlacement>),
    ),
    (
        "org.eclipse.elk.layered.nodePlacement.networkSimplex.nodeFlexibility",
        setter!(NodePlacementNetworkSimplexNodeFlexibility, |s: &str| {
            enum_value::<NodeFlexibility>(s).map(Some)
        }),
    ),
    (
        "org.eclipse.elk.nodeSize.constraints",
        setter!(NodeSizeConstraints, enum_set::<SizeConstraint>),
    ),
    (
        "org.eclipse.elk.nodeSize.minimum",
        setter!(NodeSizeMinimum, parse_vector),
    ),
    ("org.eclipse.elk.aspectRatio", setter!(AspectRatio, number)),
    (
        "org.eclipse.elk.contentAlignment",
        setter!(ContentAlignmentProp, enum_set::<ContentAlignment>),
    ),
    ("org.eclipse.elk.expandNodes", setter!(ExpandNodes, boolean)),
    (
        "org.eclipse.elk.portAlignment.default",
        setter!(PortAlignmentDefault, enum_value::<PortAlignment>),
    ),
    (
        "org.eclipse.elk.layered.layering.layerConstraint",
        setter!(LayeringLayerConstraint, enum_value::<LayerConstraint>),
    ),
    (
        "org.eclipse.elk.edgeLabels.inline",
        setter!(EdgeLabelsInline, boolean),
    ),
    (
        "org.eclipse.elk.edgeLabels.placement",
        setter!(EdgeLabelsPlacement, enum_value::<EdgeLabelPlacement>),
    ),
    // Set by Mermaid 13's ELK adapter (`@mermaid-js/layout-elk`).
    (
        "org.eclipse.elk.layered.spacing.nodeNodeBetweenLayers",
        setter!(SpacingNodeNodeBetweenLayers, number),
    ),
    (
        "org.eclipse.elk.portConstraints",
        setter!(PortConstraintsProp, enum_value::<PortConstraints>),
    ),
    (
        "org.eclipse.elk.port.side",
        setter!(PortSideProp, enum_value::<PortSide>),
    ),
    (
        "org.eclipse.elk.portAlignment.north",
        setter!(PortAlignmentNorth, |s: &str| enum_value::<PortAlignment>(s)
            .map(Some)),
    ),
    (
        "org.eclipse.elk.portAlignment.south",
        setter!(PortAlignmentSouth, |s: &str| enum_value::<PortAlignment>(s)
            .map(Some)),
    ),
    (
        "org.eclipse.elk.portAlignment.west",
        setter!(PortAlignmentWest, |s: &str| enum_value::<PortAlignment>(s)
            .map(Some)),
    ),
    (
        "org.eclipse.elk.portAlignment.east",
        setter!(PortAlignmentEast, |s: &str| enum_value::<PortAlignment>(s)
            .map(Some)),
    ),
    (
        "org.eclipse.elk.spacing.nodeSelfLoop",
        setter!(SpacingNodeSelfLoop, number),
    ),
    (
        "org.eclipse.elk.spacing.edgeLabel",
        setter!(SpacingEdgeLabel, number),
    ),
    (
        "org.eclipse.elk.spacing.individual",
        setter!(SpacingIndividual, |s: &str| individual_spacings(s)
            .map(Some)),
    ),
    // The rectangle packing options of `RECTPACKING_OPTIONS`.
    (
        "org.eclipse.elk.rectpacking.trybox",
        setter!(rp::Trybox, boolean),
    ),
    (
        "org.eclipse.elk.rectpacking.packing.compaction.rowHeightReevaluation",
        setter!(rp::PackingCompactionRowHeightReevaluation, boolean),
    ),
    (
        "org.eclipse.elk.rectpacking.packing.compaction.iterations",
        setter!(rp::PackingCompactionIterations, |s: &str| number(s)
            .map(|v| v as i32)),
    ),
    (
        "org.eclipse.elk.rectpacking.whiteSpaceElimination.strategy",
        setter!(
            rp::WhiteSpaceEliminationStrategyProp,
            enum_value::<WhiteSpaceEliminationStrategy>
        ),
    ),
    (
        "org.eclipse.elk.rectpacking.widthApproximation.strategy",
        setter!(
            rp::WidthApproximationStrategyProp,
            enum_value::<WidthApproximationStrategy>
        ),
    ),
];

/// The full id of a known option given by its id or an id suffix, or `None`
/// when it is unknown or the suffix is not unique.
pub(crate) fn option_id_by_suffix(suffix: &str) -> Option<&'static str> {
    if suffix.is_empty() {
        return None;
    }
    let mut found = None;
    for (id, _) in OPTIONS {
        if id.ends_with(suffix)
            && (suffix.len() == id.len() || id.as_bytes()[id.len() - suffix.len() - 1] == b'.')
        {
            if found.is_some() {
                return None;
            }
            found = Some(*id);
        }
    }
    found
}

/// `setOption`: stores the option on the holder when its id is known and its
/// value parses. Returns whether it was stored.
pub(crate) fn set_option(props: &mut Props, key: &str, value: &str) -> bool {
    if value == "null" {
        return false;
    }
    let Some(id) = option_id_by_suffix(key) else {
        return false;
    };
    let setter = OPTIONS.iter().find(|(i, _)| *i == id).unwrap().1;
    setter(props, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The properties, without the addresses of the keys' conversion
    /// functions: one function can have several addresses (one per codegen
    /// unit), so only the rest of the dump is compared.
    fn dump(props: &Props) -> String {
        let text = format!("{:?}", props.entries().collect::<Vec<_>>());
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(i) = rest.find("0x") {
            out.push_str(&rest[..i + 2]);
            rest = rest[i + 2..].trim_start_matches(|c: char| c.is_ascii_hexdigit());
        }
        out.push_str(rest);
        out
    }

    /// The options Mermaid hands ELK (every key and value form the oracle
    /// corpus has) parse as the test-only JSON importer parses them.
    #[test]
    fn matches_json_importer() {
        let cases: &[(&str, &str)] = &[
            ("edgeLabels.inline", "true"),
            ("edgeLabels.placement", "CENTER"),
            ("edgeLabels.placement", "HEAD"),
            ("edgeLabels.placement", "TAIL"),
            ("elk.algorithm", "elk.layered"),
            ("elk.algorithm", "elk.box"),
            ("elk.aspectRatio", "1.6"),
            ("elk.aspectRatio", "2.0"),
            ("elk.contentAlignment", "H_CENTER V_TOP"),
            ("elk.direction", "DOWN"),
            ("elk.direction", "LEFT"),
            ("elk.direction", "RIGHT"),
            ("elk.direction", "UP"),
            ("elk.expandNodes", "true"),
            ("elk.hierarchyHandling", "INCLUDE_CHILDREN"),
            ("elk.hierarchyHandling", "SEPARATE_CHILDREN"),
            ("elk.layered.considerModelOrder.strategy", "NODES_AND_EDGES"),
            (
                "elk.layered.crossingMinimization.forceNodeModelOrder",
                "false",
            ),
            ("elk.layered.cycleBreaking.strategy", "DEPTH_FIRST"),
            ("elk.layered.edgeRouting.selfLoopDistribution", "EQUALLY"),
            ("elk.layered.layering.coffmanGraham.layerBound", "4"),
            ("elk.layered.layering.layerConstraint", "FIRST"),
            ("elk.layered.layering.strategy", "NETWORK_SIMPLEX"),
            ("elk.layered.mergeEdges", "false"),
            ("elk.layered.mergeHierarchyEdges", "true"),
            ("elk.layered.nodePlacement.bk.fixedAlignment", "BALANCED"),
            (
                "elk.layered.nodePlacement.networkSimplex.nodeFlexibility",
                "PORT_POSITION",
            ),
            ("elk.layered.nodePlacement.strategy", "BRANDES_KOEPF"),
            ("elk.layered.spacing.edgeNodeBetweenLayers", "30"),
            ("elk.layered.unnecessaryBendpoints", "true"),
            ("elk.layered.wrapping.multiEdge.improveCuts", "true"),
            ("elk.layered.wrapping.multiEdge.improveWrappedEdges", "true"),
            ("elk.padding", "[top=34,left=15,bottom=15,right=15]"),
            ("elk.portAlignment.default", "CENTER"),
            ("elk.rectpacking.trybox", "true"),
            (
                "elk.rectpacking.packing.compaction.rowHeightReevaluation",
                "true",
            ),
            ("elk.rectpacking.packing.compaction.iterations", "10"),
            (
                "elk.rectpacking.whiteSpaceElimination.strategy",
                "EQUAL_BETWEEN_STRUCTURES",
            ),
            ("elk.rectpacking.widthApproximation.strategy", "SCANLINE"),
            ("elk.spacing.edgeEdge", "20"),
            (
                "elk.spacing.portsSurrounding",
                "[top=12,left=12,bottom=12,right=12]",
            ),
            ("nodeLabels.placement", "[H_CENTER V_TOP, INSIDE]"),
            ("nodeSize.constraints", "[MINIMUM_SIZE, NODE_LABELS]"),
            ("nodeSize.minimum", "(70.484375, 49)"),
            ("nodeSize.minimum", "(25.337890625, 0)"),
            ("spacing.baseValue", "40"),
            ("spacing.nodeNode", "15"),
        ];
        for &(key, value) in cases {
            let mut ours = Props::default();
            let mut theirs = Props::default();
            set_option(&mut ours, key, value);
            crate::elk::graph_json::set_option(&mut theirs, key, value);
            assert_eq!(dump(&ours), dump(&theirs), "{key} = {value}");
            assert!(
                !ours.is_empty() || key.contains("widthApproximation"),
                "{key}"
            );
        }
    }
}
