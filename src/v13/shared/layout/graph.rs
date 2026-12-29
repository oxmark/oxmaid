//! The pieces of a `LayoutGraph` every graph diagram builds the same way:
//! `packages/shared/src/layout/graph.ts` `grown.ts` and
//! `segment-clip.ts`.

use crate::v13::core::layout::types::{Dir, LayoutEdge, LayoutSpacing, Sides4, Size};
use crate::v13::core::layout::units::{BuilderMetrics, UnitProfile};
use crate::v13::core::svg::escape::js_max;

/// `sideways`: the ranks run across (`LR`, `RL`).
pub(crate) fn sideways(d: Dir) -> bool {
    matches!(d, Dir::LR | Dir::RL)
}

/// `graphSpacing`: `nodeSpacing` across the flow and `rankSpacing` along it, each the px config
/// value `px` reads (`None`: the profile's), the rank gap at least `min_rank` (in the profile's
/// units) when that is above 0. The second spacing is `turnedSpacing`: set where a drawing the
/// engine turns to run down for `availableWidth` spaces differently (never in px, whose axes
/// have one scale).
pub(crate) fn graph_spacing(
    units: &UnitProfile,
    direction: Dir,
    px: impl Fn(&str) -> Option<f64>,
    min_rank: f64,
) -> (LayoutSpacing, Option<LayoutSpacing>) {
    let b = &units.builder;
    let node = px("nodeSpacing");
    let rank = px("rankSpacing");
    let on = |across: bool| {
        let from = |px: f64, x: bool, min: f64| match x {
            true => units.x_from_px(px, min),
            false => units.y_from_px(px, min),
        };
        let node = node.map_or(b.spacing.0, |v| from(v, !across, b.min_spacing.0));
        let rank = rank.map_or(b.spacing.1, |v| from(v, across, b.min_spacing.1));
        LayoutSpacing {
            node,
            rank: if min_rank > 0.0 {
                js_max(rank, min_rank)
            } else {
                rank
            },
            edge: b.spacing.2,
        }
    };
    let spacing = on(sideways(direction));
    let down = on(false);
    let turned = down.node != spacing.node || down.rank != spacing.rank;
    (spacing, turned.then_some(down))
}

/// `groupPadding`: the profile's `groupPad`, and `titlePad` (plus `title_room`) over a title.
pub(crate) fn group_padding(b: &BuilderMetrics, titled: bool, title_room: f64) -> Sides4 {
    Sides4 {
        top: if titled {
            b.title_pad + title_room
        } else {
            b.group_pad
        },
        right: b.group_pad,
        bottom: b.group_pad,
        left: b.group_pad,
    }
}

/// `labelledEdge`: an edge of the graph; a label with any width takes its size and the
/// profile's patch.
pub(crate) fn labelled_edge(
    b: &BuilderMetrics,
    id: &str,
    source: &str,
    target: &str,
    label: Option<Size>,
    min_len: f64,
) -> LayoutEdge {
    LayoutEdge {
        id: id.to_string(),
        source: source.to_string(),
        target: target.to_string(),
        min_len,
        label: label.filter(|l| l.width > 0.0).map(|l| Size {
            width: l.width + b.label_patch.0,
            height: l.height + b.label_patch.1,
        }),
        ..Default::default()
    }
}

/// `grownBox`: a node drawn in a layout box larger than it was measured (D785).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GrownBox {
    pub width: f64,
    pub height: f64,
    /// The content's offset from the frame's top-left corner.
    pub dx: f64,
    pub dy: f64,
}

/// `grownBox(measured, box)`: a box no larger than measured (by 0.01) on an axis leaves it.
pub(crate) fn grown_box(measured: Size, layout_box: Option<Size>) -> GrownBox {
    const EPSILON: f64 = 0.01;
    let width = match layout_box {
        Some(b) if b.width > measured.width + EPSILON => b.width,
        _ => measured.width,
    };
    let height = match layout_box {
        Some(b) if b.height > measured.height + EPSILON => b.height,
        _ => measured.height,
    };
    GrownBox {
        width,
        height,
        dx: (width - measured.width) / 2.0,
        dy: (height - measured.height) / 2.0,
    }
}

/// `clipSegment` (Liang–Barsky): the part of the segment from `p` by `d` inside the closed box
/// `x0, y0, x1, y1`, as fractions of `d` `[enter, leave]`; `None` when it misses.
pub(crate) fn clip_segment(
    p: (f64, f64),
    d: (f64, f64),
    sides: (f64, f64, f64, f64),
) -> Option<(f64, f64)> {
    use crate::v13::core::svg::escape::js_min;
    let (px, py) = p;
    let (dx, dy) = d;
    let (x0, y0, x1, y1) = sides;
    let mut enter = 0.0;
    let mut leave = 1.0;
    for (d, room) in [(-dx, px - x0), (dx, x1 - px), (-dy, py - y0), (dy, y1 - py)] {
        if d == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if d < 0.0 {
            enter = js_max(enter, room / d);
        } else {
            leave = js_min(leave, room / d);
        }
    }
    (enter <= leave).then_some((enter, leave))
}
