//! `grid/layoutCore.ts`: sizes each container children-first in local
//! coordinates, then moves everything to absolute coordinates, routes the
//! edges and places the edge labels.

use std::collections::HashMap;

use super::label_spacing::{
    build_grid_label_requirements, derive_grid_container_label_gaps, GridLabelRequirements,
};
use super::placement::{build_grid_source_order, read_grid_config, resolve_grid_placements};
use super::types::*;
use crate::elk::mermaid::{LayoutData, Node};

const GROUP_ROUTING_GUTTER: f64 = 24.0;
const GROUP_ROUTING_CLEARANCE: f64 = 20.0;

/// `GridLayoutResult`.
#[derive(Clone, Debug)]
pub(crate) struct GridLayoutResult {
    pub forest: GridForest,
    pub config: GridConfig,
    /// By container (`nodes.len() + 1` slots, the root last).
    pub containers: Vec<Option<GridContainerLayoutMeta>>,
    /// Container insertion order.
    pub container_order: Vec<Cid>,
    /// By node.
    pub item_meta: Vec<Option<GridItemLayoutMeta>>,
    /// `itemMeta` insertion order.
    pub item_order: Vec<usize>,
    /// By node.
    pub source_order: Vec<usize>,
    pub label_requirements: GridLabelRequirements,
}

/// `titleBandFor`.
fn title_band_for(node: &Node, title_gap: f64) -> f64 {
    let has_label = node.label.as_deref().is_some_and(|l| !l.is_empty());
    match node.label_bbox {
        Some(b) if has_label && b.height > 0.0 => b.height + title_gap,
        _ => 0.0,
    }
}

/// `measureChild`.
fn measure_child(node: &Node) -> Result<(f64, f64), GridError> {
    if !is_finite_positive(node.width) || !is_finite_positive(node.height) {
        let show = |v: Option<f64>| v.map_or("undefined".to_string(), crate::dom::js_num);
        return Err(GridError::new(
            GridErrorCode::MissingMeasurement,
            format_args!(
                "Node \"{}\" must have width and height greater than 0 (width: {}, height: {})",
                node.id,
                show(node.width),
                show(node.height)
            ),
        ));
    }
    Ok((node.width.unwrap(), node.height.unwrap()))
}

fn sorted_dedup(mut v: Vec<f64>) -> Vec<f64> {
    // `[...new Set(values)].sort((a, b) => a - b)`.
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v.dedup_by(|a, b| a == b);
    v
}

/// `layoutContainer`.
fn layout_container(
    cid: Cid,
    data: &mut LayoutData,
    result: &mut GridLayoutResult,
) -> Result<(), GridError> {
    let root = result.forest.root();
    let config = &result.config;
    let group = (cid != root).then_some(cid);
    let (padding, title_band, gutter) = match group {
        Some(g) => {
            let node = &data.nodes[g];
            (
                node.padding.unwrap_or(0.0).max(config.container_padding),
                title_band_for(node, config.title_gap),
                GROUP_ROUTING_GUTTER,
            )
        }
        None => (0.0, 0.0, 0.0),
    };
    let content_top = if group.is_some() {
        padding + title_band + gutter
    } else {
        0.0
    };

    let direct: Vec<usize> = result.forest.children[cid]
        .iter()
        .copied()
        .filter(|&c| !data.nodes[c].is_edge_label)
        .collect();
    let (placements, mut cells) =
        resolve_grid_placements(&data.nodes, &direct, &result.source_order, config)?;
    let mut order: Vec<usize> = (0..cells.len()).collect();
    order.sort_by(|&a, &b| {
        cells[a]
            .row
            .cmp(&cells[b].row)
            .then(cells[a].column.cmp(&cells[b].column))
    });

    let mut column_widths: HashMap<i64, f64> = HashMap::new();
    let mut row_heights: HashMap<i64, f64> = HashMap::new();
    let mut rows: Vec<i64> = Vec::new();
    let mut columns: Vec<i64> = Vec::new();
    for &c in &order {
        let cell = &mut cells[c];
        let mut stack_width: f64 = 0.0;
        let mut stack_height = 0.0;
        for &p in &cell.items {
            let (w, h) = measure_child(&data.nodes[placements[p].item])?;
            stack_width = stack_width.max(w);
            stack_height += h;
        }
        if cell.items.len() > 1 {
            stack_height += config.cell_gap * (cell.items.len() - 1) as f64;
        }
        cell.width = stack_width;
        cell.height = stack_height;
        if !rows.contains(&cell.row) {
            rows.push(cell.row);
        }
        if !columns.contains(&cell.column) {
            columns.push(cell.column);
        }
        let w = column_widths.entry(cell.column).or_insert(0.0);
        *w = w.max(stack_width);
        let h = row_heights.entry(cell.row).or_insert(0.0);
        *h = h.max(stack_height);
    }
    rows.sort_unstable();
    columns.sort_unstable();
    let entries: &[(usize, usize)] = result
        .label_requirements
        .by_container
        .get(&cid)
        .map_or(&[], |v| v.as_slice());
    let gaps = derive_grid_container_label_gaps(
        &data.nodes,
        &data.edges,
        entries,
        &placements,
        &cells,
        &row_heights,
        &column_widths,
        &rows,
        &columns,
        config.row_gap,
        config.column_gap,
    );
    let row_gap_after = |row: i64| {
        config
            .row_gap
            .max(gaps.row_gap_after.get(&row).copied().unwrap_or(0.0))
    };
    let column_gap_after = |column: i64| {
        config
            .column_gap
            .max(gaps.column_gap_after.get(&column).copied().unwrap_or(0.0))
    };
    let width_of = |c: i64| column_widths.get(&c).copied().unwrap_or(0.0);
    let height_of = |r: i64| row_heights.get(&r).copied().unwrap_or(0.0);

    let mut content_width = 0.0;
    for (i, &c) in columns.iter().enumerate() {
        content_width += width_of(c)
            + if i < columns.len() - 1 {
                column_gap_after(c)
            } else {
                0.0
            };
    }
    let width = match group {
        Some(g) => (content_width + (padding + gutter) * 2.0)
            .max(data.nodes[g].label_bbox.map_or(0.0, |b| b.width) + padding * 2.0),
        None => content_width,
    };
    let content_left = if group.is_some() {
        (width - content_width) / 2.0
    } else {
        0.0
    };

    let mut column_origins: HashMap<i64, f64> = HashMap::with_capacity(columns.len());
    let mut x = content_left;
    for (i, &c) in columns.iter().enumerate() {
        column_origins.insert(c, x);
        x += width_of(c)
            + if i < columns.len() - 1 {
                column_gap_after(c)
            } else {
                0.0
            };
    }
    let mut row_origins: HashMap<i64, f64> = HashMap::with_capacity(rows.len());
    let mut y = content_top;
    for (i, &r) in rows.iter().enumerate() {
        row_origins.insert(r, y);
        y += height_of(r)
            + if i < rows.len() - 1 {
                row_gap_after(r)
            } else {
                0.0
            };
    }
    let grid_height = if rows.is_empty() {
        0.0
    } else {
        y - content_top
    };

    let (outer_left, outer_right, outer_top, outer_bottom) = if group.is_some() {
        (
            content_left - GROUP_ROUTING_CLEARANCE,
            content_left + content_width + GROUP_ROUTING_CLEARANCE,
            content_top - GROUP_ROUTING_CLEARANCE,
            content_top + grid_height + GROUP_ROUTING_CLEARANCE,
        )
    } else {
        let cg = (config.column_gap / 2.0).max(DEFAULT_CONTAINER_PADDING);
        let rg = (config.row_gap / 2.0).max(DEFAULT_CONTAINER_PADDING);
        (
            -cg,
            content_left + content_width + cg,
            -rg,
            content_top + grid_height + rg,
        )
    };

    let mut vertical = vec![outer_left, outer_right];
    let mut horizontal = vec![outer_top, outer_bottom];
    let mut left_by_column: HashMap<i64, f64> = HashMap::new();
    let mut right_by_column: HashMap<i64, f64> = HashMap::new();
    let mut top_by_row: HashMap<i64, f64> = HashMap::new();
    let mut bottom_by_row: HashMap<i64, f64> = HashMap::new();
    if let (Some(&first), Some(&last)) = (columns.first(), columns.last()) {
        left_by_column.insert(first, outer_left);
        right_by_column.insert(last, outer_right);
    }
    for w in columns.windows(2) {
        let (current, next) = (w[0], w[1]);
        let corridor = (column_origins[&current] + width_of(current) + column_origins[&next]) / 2.0;
        vertical.push(corridor);
        right_by_column.insert(current, corridor);
        left_by_column.insert(next, corridor);
    }
    if let (Some(&first), Some(&last)) = (rows.first(), rows.last()) {
        top_by_row.insert(first, outer_top);
        bottom_by_row.insert(last, outer_bottom);
    }
    for w in rows.windows(2) {
        let (current, next) = (w[0], w[1]);
        let corridor = (row_origins[&current] + height_of(current) + row_origins[&next]) / 2.0;
        horizontal.push(corridor);
        bottom_by_row.insert(current, corridor);
        top_by_row.insert(next, corridor);
    }

    for &c in &order {
        let cell = &cells[c];
        let cell_left = column_origins
            .get(&cell.column)
            .copied()
            .unwrap_or(content_left);
        let cell_top = row_origins.get(&cell.row).copied().unwrap_or(content_top);
        let cell_width = column_widths
            .get(&cell.column)
            .copied()
            .unwrap_or(cell.width);
        let cell_height = row_heights.get(&cell.row).copied().unwrap_or(cell.height);
        let vertical_factor = match cell.vertical_align {
            VAlign::Top => 0.0,
            VAlign::Bottom => 1.0,
            VAlign::Center => 0.5,
        };
        let stack_top = cell_top + (cell_height - cell.height) * vertical_factor;
        let mut item_top = stack_top;
        let count = cell.items.len();
        for (index, &p) in cell.items.iter().enumerate() {
            let placement = &placements[p];
            let item = placement.item;
            let (w, h) = measure_child(&data.nodes[item])?;
            let horizontal_factor = match placement.horizontal_align {
                HAlign::Left => 0.0,
                HAlign::Right => 1.0,
                HAlign::Center => 0.5,
            };
            let item_left = cell_left + (cell_width - w) * horizontal_factor;
            data.nodes[item].x = Some(item_left + w / 2.0);
            data.nodes[item].y = Some(item_top + h / 2.0);
            let top_corridor_y = if index > 0 {
                item_top - config.cell_gap / 2.0
            } else {
                top_by_row.get(&cell.row).copied().unwrap_or(outer_top)
            };
            let bottom_corridor_y = if index < count - 1 {
                item_top + h + config.cell_gap / 2.0
            } else {
                bottom_by_row
                    .get(&cell.row)
                    .copied()
                    .unwrap_or(outer_bottom)
            };
            if index > 0 {
                horizontal.push(top_corridor_y);
            }
            if index < count - 1 {
                horizontal.push(bottom_corridor_y);
            }
            if result.item_meta[item].is_none() {
                result.item_order.push(item);
            }
            result.item_meta[item] = Some(GridItemLayoutMeta {
                container: cid,
                row: cell.row,
                column: cell.column,
                cell_left,
                cell_top,
                cell_width,
                cell_height,
                left_corridor_x: left_by_column
                    .get(&cell.column)
                    .copied()
                    .unwrap_or(outer_left),
                right_corridor_x: right_by_column
                    .get(&cell.column)
                    .copied()
                    .unwrap_or(outer_right),
                top_corridor_y,
                bottom_corridor_y,
            });
            item_top += h + config.cell_gap;
        }
    }

    let height = if group.is_some() {
        grid_height + title_band + (padding + gutter) * 2.0
    } else {
        grid_height
    };
    if result.containers[cid].is_none() {
        result.container_order.push(cid);
    }
    result.containers[cid] = Some(GridContainerLayoutMeta {
        id: cid,
        left: 0.0,
        top: 0.0,
        width,
        height,
        content_left,
        content_top,
        content_right: if group.is_some() {
            content_left + content_width
        } else {
            content_width
        },
        content_bottom: if group.is_some() {
            content_top + grid_height
        } else {
            grid_height
        },
        vertical_corridors: sorted_dedup(vertical),
        horizontal_corridors: sorted_dedup(horizontal),
    });
    if let Some(g) = group {
        let node = &mut data.nodes[g];
        node.width = Some(width);
        node.height = Some(height);
        node.x = Some(width / 2.0);
        node.y = Some(height / 2.0);
        node.group_title_rect = (title_band > 0.0).then_some(Ltrb {
            left: 0.0,
            right: width,
            top: 0.0,
            bottom: padding + title_band,
        });
    }
    Ok(())
}

/// `materializeAbsoluteGeometry`.
fn materialize_absolute_geometry(data: &mut LayoutData, result: &mut GridLayoutResult) {
    let root = result.forest.root();
    // (container, offset x, offset y, next child)
    let mut stack: Vec<(Cid, f64, f64, usize)> = vec![(root, 0.0, 0.0, 0)];
    shift_container(result, root, 0.0, 0.0);
    while let Some(frame) = stack.last_mut() {
        let (cid, ox, oy, next) = *frame;
        let Some(&child) = result.forest.children[cid].get(next) else {
            stack.pop();
            continue;
        };
        frame.3 += 1;
        if data.nodes[child].is_edge_label {
            continue;
        }
        if let Some(meta) = result.item_meta[child].as_mut() {
            meta.cell_left += ox;
            meta.cell_top += oy;
            meta.left_corridor_x += ox;
            meta.right_corridor_x += ox;
            meta.top_corridor_y += oy;
            meta.bottom_corridor_y += oy;
        }
        let node = &mut data.nodes[child];
        let x = node.x.unwrap_or(0.0) + ox;
        let y = node.y.unwrap_or(0.0) + oy;
        node.x = Some(x);
        node.y = Some(y);
        if !node.is_group {
            continue;
        }
        let dx = x - node.width.unwrap_or(0.0) / 2.0;
        let dy = y - node.height.unwrap_or(0.0) / 2.0;
        if let Some(r) = node.group_title_rect.as_mut() {
            r.left += dx;
            r.right += dx;
            r.top += dy;
            r.bottom += dy;
        }
        shift_container(result, child, dx, dy);
        stack.push((child, dx, dy, 0));
    }
}

fn shift_container(result: &mut GridLayoutResult, cid: Cid, dx: f64, dy: f64) {
    if let Some(c) = result.containers[cid].as_mut() {
        c.left += dx;
        c.top += dy;
        c.content_left += dx;
        c.content_right += dx;
        c.content_top += dy;
        c.content_bottom += dy;
        for v in &mut c.vertical_corridors {
            *v += dx;
        }
        for v in &mut c.horizontal_corridors {
            *v += dy;
        }
    }
}

/// The placement phases of `runGridLayoutCoreInPlace`, up to routing: the
/// nodes get their absolute centers and the groups their frames.
pub(crate) fn layout_grid(data: &mut LayoutData) -> Result<GridLayoutResult, GridError> {
    let forest = super::groups::build_grid_forest(&data.nodes)?;
    let config = read_grid_config(data.grid.as_ref())?;
    let source_order = build_grid_source_order(&data.nodes);
    let label_requirements = build_grid_label_requirements(data, &forest);
    let n = data.nodes.len();
    let mut result = GridLayoutResult {
        forest,
        config,
        containers: vec![None; n + 1],
        container_order: Vec::new(),
        item_meta: vec![None; n],
        item_order: Vec::new(),
        source_order,
        label_requirements,
    };
    let groups = result.forest.post_order_groups.clone();
    for g in groups {
        layout_container(g, data, &mut result)?;
    }
    layout_container(n, data, &mut result)?;
    materialize_absolute_geometry(data, &mut result);
    Ok(result)
}
