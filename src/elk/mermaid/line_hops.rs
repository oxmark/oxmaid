//! `lineHops.ts`: the hops Mermaid draws, after painting, where two ELK edges
//! cross (`applyElkLineJumps`).

use super::line_jump::{
    apply_line_jumps_to_svg, EdgeGeom, JumpStyle, LineJumpConfig, LineJumpRewrite, RenderedEdgePath,
};
use super::{LayoutData, OptValue};

/// Radius of the arc drawn where one edge hops another.
const JUMP_RADIUS: f64 = 6.0;

/// The line jump configuration of `config.elk.lineHops`, or `None` when it
/// is `false`.
pub(crate) fn line_jump_config(data: &LayoutData) -> Option<LineJumpConfig> {
    let line_hops = data.elk.as_ref().and_then(|c| c.line_hops.as_ref());
    if line_hops == Some(&OptValue::Bool(false)) {
        return None;
    }
    Some(LineJumpConfig {
        enabled: true,
        jump_radius: JUMP_RADIUS,
        jump_style: if line_hops == Some(&OptValue::str("gap")) {
            JumpStyle::Gap
        } else {
            JumpStyle::Arc
        },
    })
}

/// The edges `applyElkLineJumps` hands the line jump code.
pub(crate) fn edge_geometries(data: &LayoutData) -> Vec<EdgeGeom> {
    data.edges
        .iter()
        .filter(|e| e.points.as_ref().is_some_and(|p| p.len() >= 2))
        .map(|e| EdgeGeom {
            id: e.id.clone(),
            points: e.points.clone().unwrap_or_default(),
            curve: e.curve.clone(),
            corner_radius: e.corner_radius,
            arrow_type_start: e.arrow_type_start.clone(),
            arrow_type_end: e.arrow_type_end.clone(),
        })
        .collect()
}

/// `applyElkLineJumps`: the drawn edge paths (`paths`, as drawn) to rewrite
/// with hops.
pub(crate) fn apply_elk_line_jumps(
    data: &LayoutData,
    paths: &[RenderedEdgePath],
) -> Vec<LineJumpRewrite> {
    let Some(config) = line_jump_config(data) else {
        return Vec::new();
    };
    apply_line_jumps_to_svg(paths, &edge_geometries(data), &config)
}

/// `applyGridLineJumps` (`grid/lineHops.ts`): the same hops, configured by
/// `config.grid.lineHops` (`normalizeLineHops`).
pub(crate) fn apply_grid_line_jumps(
    data: &LayoutData,
    paths: &[RenderedEdgePath],
) -> Vec<LineJumpRewrite> {
    let line_hops = data.grid.as_ref().and_then(|g| g.get("lineHops"));
    if matches!(line_hops, Some(crate::config::Value::Bool(false))) {
        return Vec::new();
    }
    let config = LineJumpConfig {
        enabled: true,
        jump_radius: JUMP_RADIUS,
        jump_style: if line_hops.and_then(|v| v.as_str()) == Some("gap") {
            JumpStyle::Gap
        } else {
            JumpStyle::Arc
        },
    };
    apply_line_jumps_to_svg(paths, &edge_geometries(data), &config)
}
