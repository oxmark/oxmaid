//! The JSON diagram's text output, `src/ascii/{route,draw}.ts`: the boxes of rows, joined by
//! lines that leave their row and turn in the gap between two ranks.

use std::collections::HashMap;

use super::layout::{lay_out, BoxView, FOLD_MARKER};
use super::model::JsonModel;
use crate::v13::core::ascii::{
    draw_box, draw_text, into_side, snap_route, BoxOptions, Canvas, Cell, CellRect,
};
use crate::v13::core::layout::types::{Dir, RoutePoint, Side};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::shared::ascii::{
    cell_rect, cells_of, draw_line_cells, draw_rule, finish, tee, text_of,
};
use crate::Result;

/// `CellRoute`.
struct CellRoute {
    points: Vec<Cell>,
    source: Side,
    target: Side,
}

/// `middle`: the line of a row its key and its port are on.
fn middle(height: f64) -> i64 {
    ((height - 1.0) / 2.0).floor() as i64
}

/// `Port`: a row with children, the row of each child, and the rows its line spans.
struct Port {
    /// The cell right of the row's box.
    x: i64,
    y: i64,
    /// Each child's box and row.
    children: Vec<(usize, i64)>,
    lo: i64,
    hi: i64,
}

impl Port {
    fn within(&self, y: i64) -> bool {
        y >= self.lo && y <= self.hi
    }

    /// `outside(self, other)`: `other` must take a column further left.
    fn outside(&self, other: &Port) -> bool {
        self.within(other.y) || self.children.iter().any(|c| other.within(c.1))
    }
}

/// `ordered`: the ports from the innermost column out.
fn ordered(ports: &[Port]) -> Vec<usize> {
    let mut rest: Vec<usize> = (0..ports.len()).collect();
    rest.sort_by_key(|&i| ports[i].y);
    let mut out = Vec::with_capacity(ports.len());
    while !rest.is_empty() {
        let free = rest
            .iter()
            .position(|&p| !rest.iter().any(|&q| q != p && ports[p].outside(&ports[q])));
        out.push(rest.remove(free.unwrap_or(0)));
    }
    out
}

/// `mirror`: `RL` is routed as `LR`, mirrored.
fn mirror(r: &CellRect) -> CellRect {
    CellRect {
        x: -r.right(),
        ..*r
    }
}

/// `rowRoutes`: a line per child from its row, each row in its own column of the gap, which
/// widens to hold them.
fn row_routes(boxes: &[BoxView<'_>], rects: &mut [Option<CellRect>], rl: bool) -> Vec<CellRoute> {
    if rl {
        for r in rects.iter_mut().flatten() {
            *r = mirror(r);
        }
    }
    let by_id: HashMap<&str, usize> = boxes.iter().enumerate().map(|(i, b)| (b.id(), i)).collect();
    let mut ranks: Vec<Vec<usize>> = Vec::new();
    for (i, b) in boxes.iter().enumerate() {
        if rects[i].is_some() {
            if ranks.len() <= b.bx.depth {
                ranks.resize(b.bx.depth + 1, Vec::new());
            }
            ranks[b.bx.depth].push(i);
        }
    }
    let (source, target) = if rl {
        (Side::Left, Side::Right)
    } else {
        (Side::Right, Side::Left)
    };
    let mut out = Vec::new();
    let mut shift = 0;
    for (k, rank) in ranks.iter().enumerate() {
        for &i in rank {
            if let Some(r) = &mut rects[i] {
                r.x += shift;
            }
        }
        // `portsOf`.
        let mut ports = Vec::new();
        let mut far = i64::MIN;
        for &i in rank {
            let Some(at) = rects[i] else { continue };
            far = far.max(at.right());
            for row in &boxes[i].rows {
                let children: Vec<(usize, i64)> = row
                    .row
                    .children
                    .iter()
                    .filter_map(|id| by_id.get(id).copied())
                    .filter_map(|c| Some((c, rects[c]?.y + 1)))
                    .collect();
                if children.is_empty() {
                    continue;
                }
                let y = at.y + row.y as i64 + middle(row.height);
                let lo = children.iter().fold(y, |a, c| a.min(c.1));
                let hi = children.iter().fold(y, |a, c| a.max(c.1));
                ports.push(Port {
                    x: at.right() + 1,
                    y,
                    children,
                    lo,
                    hi,
                });
            }
        }
        if ports.is_empty() {
            continue;
        }
        let near = ranks
            .get(k + 1)
            .into_iter()
            .flatten()
            .filter_map(|&i| rects[i].map(|r| r.x))
            .min();
        if let Some(near) = near {
            shift += (ports.len() as i64 + 3 - (near + shift - far)).max(0);
        }
        // `gapRoutes`.
        let mut columns = vec![0; ports.len()];
        for (column, p) in (far + 2..).zip(ordered(&ports)) {
            columns[p] = column;
        }
        for (p, &column) in ports.iter().zip(&columns) {
            for &(c, y) in &p.children {
                let Some(child) = rects[c] else { continue };
                let at = |x: i64, y: i64, h| RoutePoint {
                    x: x as f64,
                    y: y as f64,
                    h,
                };
                let mut points = snap_route(&[
                    at(p.x, p.y, true),
                    at(column, p.y, true),
                    at(column, y, false),
                    at(child.x + shift - 1, y, true),
                ]);
                if rl {
                    for p in &mut points {
                        p.x = -p.x;
                    }
                }
                out.push(CellRoute {
                    points,
                    source,
                    target,
                });
            }
        }
    }
    if rl {
        for r in rects.iter_mut().flatten() {
            *r = mirror(r);
        }
    }
    // `onCanvas`.
    let left = rects.iter().flatten().map(|r| r.x).min().unwrap_or(0);
    if left < 0 {
        for r in rects.iter_mut().flatten() {
            r.x -= left;
        }
        for p in out.iter_mut().flat_map(|r| &mut r.points) {
            p.x -= left;
        }
    }
    out
}

pub(crate) fn ascii(model: &JsonModel, ctx: &RenderContext<'_>) -> Result<String> {
    let laid = lay_out(model, ctx);
    let (boxes, layout) = (&laid.boxes, &laid.layout);
    // `cellDrawing`.
    let mut rects: Vec<Option<CellRect>> = boxes
        .iter()
        .map(|b| {
            let n = layout.nodes.get(b.id())?;
            let r = cell_rect(n.x, n.y, n.width, n.height);
            Some(CellRect {
                height: r.height.min(b.height as i64),
                ..r
            })
        })
        .collect();
    let routes = match model.direction {
        Dir::LR | Dir::RL => row_routes(boxes, &mut rects, model.direction == Dir::RL),
        _ => layout
            .edges
            .iter()
            .map(|(_, e)| CellRoute {
                points: snap_route(&e.points),
                source: e.ports.0,
                target: e.ports.1,
            })
            .collect(),
    };

    // `drawJson`.
    let glyphs = ctx.ascii.glyphs();
    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let mut ends = Vec::with_capacity(2 * routes.len());
    for route in &routes {
        let cells = cells_of(&route.points);
        let (Some(&first), Some(&last)) = (cells.first(), cells.last()) else {
            continue;
        };
        let (source, target) = (into_side(route.source), into_side(route.target));
        draw_line_cells(&mut canvas, glyphs, &cells, source, target, None, 1);
        ends.push((first, source));
        ends.push((last, target));
    }
    let marker = FOLD_MARKER.trim_end();
    for (b, r) in boxes.iter().zip(&rects) {
        let Some(r) = r else { continue };
        draw_box(&mut canvas, glyphs, r, &BoxOptions::default());
        let key_x = r.x + b.key_x as i64;
        let value_x = r.x + b.value_x as i64;
        if let Some(header) = &b.header {
            let mut x = key_x;
            if b.bx.stub {
                draw_text(&mut canvas, x, r.y + 1, marker);
                x += FOLD_MARKER.len() as i64;
            }
            draw_text(&mut canvas, x, r.y + 1, &text_of(header, 0));
            if !b.bx.stub {
                draw_rule(&mut canvas, glyphs, r, r.y + b.header_height as i64 - 1);
            }
        }
        for row in &b.rows {
            let y = r.y + row.y as i64;
            let port = y + middle(row.height);
            if let Some(key) = &row.key {
                draw_text(&mut canvas, key_x, port, &text_of(key, 0));
            }
            if row.row.folded {
                draw_text(&mut canvas, value_x, port, marker);
            }
            let x = value_x + row.offset as i64;
            for i in 0..row.value.lines.len() {
                draw_text(&mut canvas, x, y + i as i64, &text_of(&row.value, i));
            }
        }
    }
    for (at, into) in ends {
        tee(&mut canvas, &glyphs.tee, glyphs.unicode, at, into, 1);
    }
    finish(&canvas, None, ctx.ascii.max_width)
}
