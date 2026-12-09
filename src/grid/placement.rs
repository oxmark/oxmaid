//! `grid/placement.ts` and `utils/gridPlacement.ts`: normalizes the grid
//! options and assigns each direct child of a container to a cell.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use super::types::*;
use crate::config::Value;
use crate::elk::mermaid::Node;

/// `compareCodeUnits`: UTF-16 code unit order.
pub(crate) fn compare_code_units(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a.cmp(b);
    }
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `buildGridSourceOrder`: first occurrence index by id, over the nodes the
/// predicate keeps.
pub(crate) fn build_grid_source_order(nodes: &[Node]) -> Vec<usize> {
    // By node index; ids are unique (the forest rejects duplicates).
    let mut order = vec![usize::MAX; nodes.len()];
    let mut index = 0;
    for (i, node) in nodes.iter().enumerate() {
        if node.is_edge_label {
            continue;
        }
        order[i] = index;
        index += 1;
    }
    order
}

fn number_option(raw: Option<&Value>, key: &str, default: f64) -> f64 {
    match raw.and_then(|r| r.get(key)) {
        Some(Value::Num(n)) if n.is_finite() && *n >= 0.0 => *n,
        _ => default,
    }
}

/// `validateGridCoordinate`.
pub(crate) fn validate_coordinate(
    placement_id: &str,
    field: &str,
    value: Option<&Coord>,
    node_id: &str,
) -> Result<Option<i64>, GridError> {
    match value {
        None => Ok(None),
        Some(Coord::Int(v)) => Ok(Some(*v)),
        Some(Coord::Invalid { received, ty }) => {
            let context = if node_id == placement_id {
                String::new()
            } else {
                format!(" (node \"{node_id}\")")
            };
            Err(GridError::new(
                GridErrorCode::InvalidCoordinate,
                format_args!(
                    "Invalid {field} for placement \"{placement_id}\"{context}: expected a safe integer; received {received} ({ty})."
                ),
            ))
        }
    }
}

/// `readGridConfig`, plus the coordinate validation Mermaid runs on the
/// placement map when it builds the diagram.
pub(crate) fn read_grid_config(raw: Option<&Value>) -> Result<GridConfig, GridError> {
    let raw = raw.filter(|r| matches!(r, Value::Map(_)));
    let mut placements = HashMap::new();
    if let Some(Value::Map(m)) = raw.and_then(|r| r.get("placements")) {
        for (key, value) in m {
            let list: Vec<GridItemMeta> = match value {
                Value::List(items) => items.iter().map(GridItemMeta::from_value).collect(),
                v => vec![GridItemMeta::from_value(v)],
            };
            for (i, p) in list.iter().enumerate() {
                let id = if matches!(value, Value::List(_)) {
                    format!("{key}[{i}]")
                } else {
                    key.clone()
                };
                validate_coordinate(&id, "row", p.row.as_ref(), &id)?;
                validate_coordinate(&id, "column", p.column.as_ref(), &id)?;
            }
            placements.insert(key.clone(), list);
        }
    }
    let curve = raw
        .and_then(|r| r.get("curve"))
        .and_then(Value::as_str)
        .and_then(|c| GRID_CURVES.iter().find(|&&k| k == c).copied())
        .unwrap_or("rounded");
    let edge_corner_radius = match raw.and_then(|r| r.get("edgeCornerRadius")) {
        Some(Value::Num(n)) if n.is_finite() && *n >= 0.0 => *n,
        _ => DEFAULT_EDGE_CORNER_RADIUS,
    };
    Ok(GridConfig {
        placements,
        columns: number_option(raw, "columns", 0.0).trunc(),
        row_gap: number_option(raw, "rowGap", 50.0),
        column_gap: number_option(raw, "columnGap", 50.0),
        cell_gap: number_option(raw, "cellGap", 20.0),
        container_padding: number_option(raw, "containerPadding", DEFAULT_CONTAINER_PADDING),
        title_gap: number_option(raw, "titleGap", 8.0),
        horizontal_align: raw
            .and_then(|r| r.get("horizontalAlign"))
            .and_then(Value::as_str)
            .and_then(HAlign::parse)
            .unwrap_or_default(),
        vertical_align: raw
            .and_then(|r| r.get("verticalAlign"))
            .and_then(Value::as_str)
            .and_then(VAlign::parse)
            .unwrap_or_default(),
        curve,
        edge_corner_radius,
    })
}

/// `GridResolvedPlacement`.
#[derive(Clone, Debug)]
pub(crate) struct GridResolvedPlacement {
    pub item: usize,
    pub row: i64,
    pub column: i64,
    pub horizontal_align: HAlign,
    pub vertical_align: VAlign,
    pub explicit_row: bool,
    pub explicit_column: bool,
    pub explicit_cell: bool,
}

/// `GridCellStack`: the placements are indices into the resolved list.
#[derive(Clone, Debug)]
pub(crate) struct GridCellStack {
    pub row: i64,
    pub column: i64,
    pub items: Vec<usize>,
    pub width: f64,
    pub height: f64,
    pub vertical_align: VAlign,
}

fn placement_id(node: &Node) -> &str {
    node.placement_id.as_deref().unwrap_or(&node.id)
}

/// `resolveItemPlacement`.
fn resolve_item_placement(
    item: usize,
    node: &Node,
    config: &GridConfig,
    occurrence: usize,
) -> Result<GridResolvedPlacement, GridError> {
    let authored = placement_id(node);
    let empty = GridItemMeta::default();
    let from_config = config
        .placements
        .get(authored)
        .and_then(|l| l.get(occurrence))
        .unwrap_or(&empty);
    let meta = &node.grid;
    let row = meta.row.as_ref().or(from_config.row.as_ref());
    let column = meta.column.as_ref().or(from_config.column.as_ref());
    let row = validate_coordinate(authored, "row", row, &node.id)?;
    let column = validate_coordinate(authored, "column", column, &node.id)?;
    Ok(GridResolvedPlacement {
        item,
        row: row.unwrap_or(0),
        column: column.unwrap_or(0),
        horizontal_align: meta
            .horizontal_align
            .or(from_config.horizontal_align)
            .unwrap_or(config.horizontal_align),
        vertical_align: meta
            .vertical_align
            .or(from_config.vertical_align)
            .unwrap_or(config.vertical_align),
        explicit_row: row.is_some(),
        explicit_column: column.is_some(),
        explicit_cell: row.is_some() && column.is_some(),
    })
}

/// `resolveGridPlacements`: the resolved placements (in source order) and
/// the cells, in insertion order.
pub(crate) fn resolve_grid_placements(
    nodes: &[Node],
    items: &[usize],
    source_order: &[usize],
    config: &GridConfig,
) -> Result<(Vec<GridResolvedPlacement>, Vec<GridCellStack>), GridError> {
    let mut sorted: Vec<usize> = items.to_vec();
    sorted.sort_by(|&a, &b| {
        source_order[a]
            .cmp(&source_order[b])
            .then_with(|| compare_code_units(&nodes[a].id, &nodes[b].id))
    });
    let mut occurrences: HashMap<&str, usize> = HashMap::new();
    let mut resolved = Vec::with_capacity(sorted.len());
    for &item in &sorted {
        let id = placement_id(&nodes[item]);
        let occurrence = occurrences.entry(id).or_insert(0);
        resolved.push(resolve_item_placement(
            item,
            &nodes[item],
            config,
            *occurrence,
        )?);
        *occurrence += 1;
    }

    let mut cells: Vec<GridCellStack> = Vec::new();
    let mut cell_index: HashMap<(i64, i64), usize> = HashMap::new();
    let mut occupied: HashSet<(i64, i64)> = HashSet::new();
    for (k, p) in resolved.iter().enumerate() {
        if !p.explicit_cell {
            continue;
        }
        let key = (p.row, p.column);
        occupied.insert(key);
        if let Some(&c) = cell_index.get(&key) {
            let cell = &mut cells[c];
            if cell.vertical_align != p.vertical_align {
                return Err(GridError::new(
                    GridErrorCode::CellAlignmentConflict,
                    format_args!(
                        "Conflicting vertical alignment in cell ({}, {})",
                        p.row, p.column
                    ),
                ));
            }
            cell.items.push(k);
        } else {
            cell_index.insert(key, cells.len());
            cells.push(GridCellStack {
                row: p.row,
                column: p.column,
                items: vec![k],
                width: 0.0,
                height: 0.0,
                vertical_align: p.vertical_align,
            });
        }
    }

    let candidate_columns: i64 = if config.columns > 0.0 {
        config.columns.min(9e15) as i64
    } else {
        ((sorted.len() as f64).sqrt().ceil() as i64).max(1)
    };
    let mut next_auto: i64 = 0;
    let mut next_column_by_row: HashMap<i64, i64> = HashMap::new();
    let mut next_row_by_column: HashMap<i64, i64> = HashMap::new();
    for k in 0..resolved.len() {
        let p = &mut resolved[k];
        if p.explicit_cell {
            continue;
        }
        if p.explicit_row {
            let mut column = *next_column_by_row.get(&p.row).unwrap_or(&1);
            while occupied.contains(&(p.row, column)) {
                column += 1;
            }
            p.column = column;
            next_column_by_row.insert(p.row, column + 1);
        } else if p.explicit_column {
            let mut row = *next_row_by_column.get(&p.column).unwrap_or(&1);
            while occupied.contains(&(row, p.column)) {
                row += 1;
            }
            p.row = row;
            next_row_by_column.insert(p.column, row + 1);
        } else {
            loop {
                let row = next_auto.div_euclid(candidate_columns) + 1;
                let column = next_auto.rem_euclid(candidate_columns) + 1;
                next_auto += 1;
                if !occupied.contains(&(row, column)) {
                    p.row = row;
                    p.column = column;
                    break;
                }
            }
        }
        let key = (p.row, p.column);
        occupied.insert(key);
        // `cells.set(key, ...)`: a new key, as the cell was free.
        cell_index.insert(key, cells.len());
        cells.push(GridCellStack {
            row: p.row,
            column: p.column,
            items: vec![k],
            width: 0.0,
            height: 0.0,
            vertical_align: p.vertical_align,
        });
    }
    Ok((resolved, cells))
}
