//! Group frames and edge labels of the graph diagrams: `packages/shared/src/ascii/graph.ts`.

use super::diagram::{cell_rect, write_label};
use crate::v13::core::ascii::{
    draw_box, opposite, BoxOptions, Canvas, Cell, CellRect, Dir4, GlyphSet,
};
use crate::v13::core::layout::types::{LayoutModel, Point};
use crate::v13::core::text::MeasuredLabel;

/// `LabelWriter`: writes a label's lines in a `width`-cell-wide block from (x, y).
pub(crate) type LabelWriter<'a> = &'a dyn Fn(&mut Canvas, &MeasuredLabel, i64, i64, i64);

/// `listWriter`: a list item's marker as the glyph set has it.
pub(crate) fn list_writer(
    glyphs: &GlyphSet,
) -> impl Fn(&mut Canvas, &MeasuredLabel, i64, i64, i64) {
    let bullet = (!glyphs.unicode).then_some('-');
    move |canvas, label, x, y, width| write_label(canvas, label, x, y, width, bullet)
}

/// `groupTitleRect`.
pub(crate) fn group_title_rect(title: Point, label: &MeasuredLabel) -> CellRect {
    cell_rect(title.x, title.y, label.width, label.height.max(1.0))
}

/// An edge's end: the box it ends at, the cell before that box, and the direction into it.
#[derive(Debug, Clone)]
pub(crate) struct EdgeEnd<'a> {
    pub at: &'a str,
    pub cell: Cell,
    pub into: Dir4,
}

/// `drawFrames`: each group's frame, outermost first, its title on the top border. Returns the
/// cells either side of each title, for [`clear_gaps`].
pub(crate) fn draw_frames<'a>(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    groups: impl IntoIterator<Item = (&'a str, &'a MeasuredLabel)>,
    layout: &LayoutModel,
    write: LabelWriter<'_>,
) -> Vec<Cell> {
    draw_frames_with(canvas, glyphs, groups, layout, write, |_, at| {
        [Cell::new(at.x - 1, at.y), Cell::new(at.x + at.width, at.y)]
    })
}

/// [`draw_frames`] with the type's own cells either side of a title (`gapsOf`).
pub(crate) fn draw_frames_with<'a>(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    groups: impl IntoIterator<Item = (&'a str, &'a MeasuredLabel)>,
    layout: &LayoutModel,
    write: LabelWriter<'_>,
    gaps_of: impl Fn(&MeasuredLabel, &CellRect) -> [Cell; 2],
) -> Vec<Cell> {
    let mut gaps = Vec::new();
    for (id, label) in groups {
        let Some(g) = layout.groups.get(id) else {
            continue;
        };
        let r = cell_rect(g.x, g.y, g.width, g.height);
        draw_box(canvas, glyphs, &r, &BoxOptions::default());
        if label.width == 0.0 {
            continue;
        }
        let at = group_title_rect(g.title, label);
        write(canvas, label, at.x, at.y, at.width);
        gaps.extend(gaps_of(label, &at));
    }
    gaps
}

/// `clearGaps`: a space either side of a title, where the border is still plain.
pub(crate) fn clear_gaps(canvas: &mut Canvas, glyphs: &GlyphSet, gaps: &[Cell]) {
    for c in gaps {
        if canvas.get(c.x, c.y) == glyphs.solid.h {
            canvas.clear(c.x, c.y);
        }
    }
}

/// `drawMarkers`: the gaps of [`clear_gaps`], then each end's marker, which points back into
/// the frame it is reached from inside of.
pub(crate) fn draw_markers<'a, E>(
    canvas: &mut Canvas,
    glyphs: &GlyphSet,
    ends: &[E],
    layout: &LayoutModel,
    gaps: &[Cell],
    end: impl Fn(&E) -> EdgeEnd<'a>,
    glyph: impl Fn(&E, Dir4) -> Option<char>,
) {
    clear_gaps(canvas, glyphs, gaps);
    for e in ends {
        let at = end(e);
        let into = if on_frame(layout, &at) {
            opposite(at.into)
        } else {
            at.into
        };
        if let Some(head) = glyph(e, into) {
            canvas.set(at.cell.x, at.cell.y, head);
        }
    }
}

/// `drawEdgeLabels`: each edge's label where the layout put it, over a blank patch a cell
/// wider each side.
pub(crate) fn draw_edge_labels<'a>(
    canvas: &mut Canvas,
    edges: impl IntoIterator<Item = (&'a str, &'a MeasuredLabel)>,
    layout: &LayoutModel,
    write: LabelWriter<'_>,
) {
    for (id, label) in edges {
        let Some(at) = layout.edges.get(id).and_then(|e| e.label) else {
            continue;
        };
        if label.width == 0.0 {
            continue;
        }
        let r = cell_rect(at.x, at.y, label.width, label.height.max(1.0));
        for y in r.y..r.y + r.height {
            for x in r.x - 1..=r.x + r.width {
                canvas.clear(x, y);
            }
        }
        write(canvas, label, r.x, r.y, r.width);
    }
}

/// `writeBoxLabel`: a label inside the border of box `r`, centred.
pub(crate) fn write_box_label(
    canvas: &mut Canvas,
    label: &MeasuredLabel,
    r: &CellRect,
    write: LabelWriter<'_>,
) {
    let top = r.y + (r.height - label.lines.len() as i64).div_euclid(2);
    write(canvas, label, r.x + 1, top, r.width - 2);
}

/// `onFrame`: whether a line's end is on the frame of the group it ends at: an edge between a
/// group and its own member.
pub(crate) fn on_frame(layout: &LayoutModel, end: &EdgeEnd<'_>) -> bool {
    let Some(g) = layout.groups.get(end.at) else {
        return false;
    };
    let r = cell_rect(g.x, g.y, g.width, g.height);
    let Cell { x, y } = end.cell;
    let in_x = x >= r.x && x < r.x + r.width;
    let in_y = y >= r.y && y < r.y + r.height;
    (in_x && (y == r.y || y == r.bottom())) || (in_y && (x == r.x || x == r.right()))
}
