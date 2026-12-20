//! The C4 grid (D454): each boundary's elements in rows of `c4ShapeInRow`, then the boundaries
//! inside it in rows of `c4BoundaryInRow`, each boundary sized bottom-up round its contents
//! with its header inside its frame, then placed top-down; a `direction` sets the fill order.
//!
//! Ports `packages/diagram-c4/src/layout/grid.ts`.

use crate::v13::core::svg::escape::{js_max, js_min};

use super::layout::{Group, Node};
use super::{C4Model, Dir};

/// The gaps and margins the grid uses (`GridSpacing`).
pub(crate) struct Spacing {
    pub shape_gap_x: f64,
    pub shape_gap_y: f64,
    pub group_gap_x: f64,
    pub group_gap_y: f64,
    pub pad: f64,
    pub next_line_padding_x: f64,
    pub head_pad_x: f64,
    pub shape_in_row: f64,
    pub boundary_in_row: f64,
}

/// `brokenCycles`: the boundaries' parents with every parent cycle broken, and the boundaries
/// moved to the top level.
pub(crate) fn broken_cycles(model: &C4Model) -> Vec<isize> {
    let n = model.boundaries.len();
    let mut parents: Vec<isize> = model
        .boundaries
        .iter()
        .map(|b| {
            if b.parent >= 0 && (b.parent as usize) < n {
                b.parent
            } else {
                -1
            }
        })
        .collect();
    let mut state = vec![0u8; n];
    let mut walk = Vec::new();
    for start in 0..n {
        if state[start] != 0 {
            continue;
        }
        walk.clear();
        let mut at = start as isize;
        while at >= 0 && state[at as usize] == 0 {
            state[at as usize] = 1;
            walk.push(at as usize);
            at = parents[at as usize];
        }
        if at >= 0 && state[at as usize] == 1 {
            let from = walk.iter().position(|&i| i == at as usize).unwrap_or(0);
            if let Some(&first) = walk[from..].iter().min() {
                parents[first] = -1;
            }
        }
        for &i in &walk {
            state[i] = 2;
        }
    }
    parents
}

/// A box the grid places, with what a row reads of it.
#[derive(Clone, Copy)]
struct GBox {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    port_middle: Option<f64>,
    gap_after: Option<f64>,
}

struct Rows {
    per_row: f64,
    gap_x: f64,
    gap_y: f64,
    indent: f64,
}

/// What a fill order does (`Flow`): columns (LR, RL) and reversed (BT, RL).
fn flow_of(d: Option<Dir>) -> (bool, bool) {
    match d.unwrap_or(Dir::TB) {
        Dir::TB => (false, false),
        Dir::BT => (false, true),
        Dir::LR => (true, false),
        Dir::RL => (true, true),
    }
}

fn rows(boxes: &mut [GBox], layout: &Rows, columns: bool, reversed: bool) -> (f64, f64) {
    if !columns {
        return horizontal(boxes, layout, reversed);
    }
    let size = columns_of(boxes, layout);
    if reversed {
        for b in boxes.iter_mut() {
            b.x = size.0 - b.x - b.w;
        }
    }
    size
}

fn middle_of(b: &GBox) -> f64 {
    b.port_middle.unwrap_or(b.h / 2.0)
}

/// The members per line: `perRow` as a count (at least 1).
fn per_row(n: f64) -> usize {
    if n >= 1.0 && n < usize::MAX as f64 {
        n as usize
    } else {
        1
    }
}

fn horizontal(boxes: &mut [GBox], l: &Rows, reversed: bool) -> (f64, f64) {
    let per = per_row(l.per_row);
    let least = if boxes.len() > per {
        js_min(0.0, l.indent)
    } else {
        0.0
    };
    // Each line: from, to, middle, height.
    let mut lines: Vec<(usize, usize, Option<f64>, f64)> = Vec::new();
    let mut width = 0.0;
    let mut from = 0;
    while from < boxes.len() {
        let to = boxes.len().min(from + per);
        let x = (if from == 0 { 0.0 } else { l.indent }) - least;
        let mut at = x;
        let last = to - from - 1;
        for (k, b) in boxes[from..to].iter_mut().enumerate() {
            b.x = at;
            at += b.w
                + if k < last {
                    js_max(l.gap_x, b.gap_after.unwrap_or(0.0))
                } else {
                    0.0
                };
        }
        width = js_max(width, at);
        let members = &boxes[from..to];
        let aligned = members.iter().any(|b| b.port_middle.is_some());
        let middle = aligned.then(|| {
            members
                .iter()
                .map(middle_of)
                .fold(f64::NEG_INFINITY, js_max)
        });
        let h = members.iter().fold(0.0, |acc, b| {
            js_max(acc, middle.map_or(0.0, |m| m - middle_of(b)) + b.h)
        });
        lines.push((from, to, middle, h));
        from = to;
    }
    let mut y = 0.0;
    let mut place = |line: &(usize, usize, Option<f64>, f64), boxes: &mut [GBox]| {
        let (from, to, middle, h) = *line;
        for b in &mut boxes[from..to] {
            let off = match middle {
                Some(m) => m - middle_of(b),
                None if reversed => h - b.h,
                None => 0.0,
            };
            b.y = y + off;
        }
        y += h + l.gap_y;
    };
    if reversed {
        for line in lines.iter().rev() {
            place(line, boxes);
        }
    } else {
        for line in &lines {
            place(line, boxes);
        }
    }
    (width, if boxes.is_empty() { 0.0 } else { y - l.gap_y })
}

fn columns_of(boxes: &mut [GBox], l: &Rows) -> (f64, f64) {
    let mut swapped: Vec<GBox> = boxes
        .iter()
        .map(|b| GBox {
            x: b.y,
            y: b.x,
            w: b.h,
            h: b.w,
            port_middle: None,
            gap_after: None,
        })
        .collect();
    let (height, width) = horizontal(
        &mut swapped,
        &Rows {
            per_row: l.per_row,
            gap_x: l.gap_y,
            gap_y: l.gap_x,
            indent: l.indent,
        },
        false,
    );
    for (b, s) in boxes.iter_mut().zip(&swapped) {
        b.x = s.y;
        b.y = s.x;
    }
    (width, height)
}

/// Where a group's elements and child boundaries start (`Offsets`).
#[derive(Clone, Copy, Default)]
struct Offsets {
    nodes_x: f64,
    nodes_y: f64,
    kids_x: f64,
    kids_y: f64,
}

/// `placeGrid`: `order` holds group ids, parents before children, the top level first.
pub(crate) fn place_grid(
    groups: &mut [Group],
    nodes: &mut [Node],
    order: &[usize],
    s: &Spacing,
    header: &mut dyn FnMut(&mut Group, f64),
) {
    let mut offsets = vec![Offsets::default(); groups.len()];
    for &g in order.iter().rev() {
        offsets[g] = size_group(groups, nodes, g, s, header);
    }
    for &g in order {
        let group = &groups[g];
        let top = group.index < 0;
        let left = group.x + if top { 0.0 } else { s.pad };
        let first = group.y + if top { 0.0 } else { group.head + s.pad };
        let at = offsets[g];
        let depth = group.depth;
        let kids = group.kids.clone();
        for &n in &groups[g].nodes {
            nodes[n].x += left + at.nodes_x;
            nodes[n].y += first + at.nodes_y;
        }
        for k in kids {
            let kid = &mut groups[k];
            kid.x += left + at.kids_x;
            kid.y += first + at.kids_y;
            kid.depth = depth + 1;
        }
    }
}

fn size_group(
    groups: &mut [Group],
    nodes: &mut [Node],
    g: usize,
    s: &Spacing,
    header: &mut dyn FnMut(&mut Group, f64),
) -> Offsets {
    let (columns, reversed) = flow_of(groups[g].direction);
    let mut boxes: Vec<GBox> = groups[g]
        .nodes
        .iter()
        .map(|&n| {
            let n = &nodes[n];
            GBox {
                x: n.x,
                y: n.y,
                w: n.w,
                h: n.h,
                port_middle: n.port_middle,
                gap_after: n.gap_after,
            }
        })
        .collect();
    let (grid_w, grid_h) = rows(
        &mut boxes,
        &Rows {
            per_row: s.shape_in_row,
            gap_x: s.shape_gap_x,
            gap_y: s.shape_gap_y,
            indent: s.next_line_padding_x,
        },
        columns,
        reversed,
    );
    for (k, &n) in groups[g].nodes.iter().enumerate() {
        nodes[n].x = boxes[k].x;
        nodes[n].y = boxes[k].y;
    }
    let mut kid_boxes: Vec<GBox> = groups[g]
        .kids
        .iter()
        .map(|&k| {
            let k = &groups[k];
            GBox {
                x: k.x,
                y: k.y,
                w: k.w,
                h: k.h,
                port_middle: None,
                gap_after: None,
            }
        })
        .collect();
    let (kids_w, kids_h) = rows(
        &mut kid_boxes,
        &Rows {
            per_row: s.boundary_in_row,
            gap_x: s.group_gap_x,
            gap_y: s.group_gap_y,
            indent: 0.0,
        },
        columns,
        reversed,
    );
    let kids = groups[g].kids.clone();
    for (k, id) in kids.into_iter().enumerate() {
        groups[id].x = kid_boxes[k].x;
        groups[id].y = kid_boxes[k].y;
    }
    let gap = if columns {
        s.group_gap_x
    } else {
        s.group_gap_y
    };
    let nodes_size = if columns { grid_w } else { grid_h };
    let kids_size = if columns { kids_w } else { kids_h };
    let between = if nodes_size > 0.0 && kids_size > 0.0 {
        gap
    } else {
        0.0
    };
    let after_nodes = nodes_size + between;
    let after_kids = kids_size + between;
    let (n_off, k_off) = if reversed {
        (after_kids, 0.0)
    } else {
        (0.0, after_nodes)
    };
    let offsets = if columns {
        Offsets {
            nodes_x: n_off,
            nodes_y: 0.0,
            kids_x: k_off,
            kids_y: 0.0,
        }
    } else {
        Offsets {
            nodes_x: 0.0,
            nodes_y: n_off,
            kids_x: 0.0,
            kids_y: k_off,
        }
    };
    let content_w = if columns {
        grid_w + between + kids_w
    } else {
        js_max(grid_w, kids_w)
    };
    let group = &mut groups[g];
    if group.index < 0 {
        group.w = content_w;
        group.h = if columns {
            js_max(grid_h, kids_h)
        } else {
            grid_h + between + kids_h
        };
        return offsets;
    }
    header(group, content_w);
    group.w = js_max(content_w + 2.0 * s.pad, group.head_w + 2.0 * s.head_pad_x);
    group.h = if columns {
        group.head + s.pad + js_max(grid_h, kids_h) + s.pad
    } else {
        group.head + s.pad + grid_h + between + kids_h + s.pad
    };
    offsets
}
