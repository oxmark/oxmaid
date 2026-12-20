//! The pieces of a `LayoutGraph` every graph diagram builds the same way:
//! `packages/shared/src/layout/graph.ts` (the px profile: SVG output only), `grown.ts` and
//! `segment-clip.ts`.

use crate::v13::core::layout::types::{Dir, LayoutEdge, LayoutSpacing, Sides4, Size};
use crate::v13::core::layout::units::BuilderMetrics;
use crate::v13::core::svg::escape::js_max;

/// `sideways`: the ranks run across (`LR`, `RL`).
pub(crate) fn sideways(d: Dir) -> bool {
    matches!(d, Dir::LR | Dir::RL)
}

/// `graphSpacing` with the px profile: `nodeSpacing` across the flow and `rankSpacing` along it,
/// each the px config value `px` reads (`None`: the profile's), at least 0; the rank gap at
/// least `min_rank` when that is above 0. The px profile spaces both axes alike, so there is
/// never a `turnedSpacing`.
pub(crate) fn graph_spacing(
    b: &BuilderMetrics,
    px: impl Fn(&str) -> Option<f64>,
    min_rank: f64,
) -> LayoutSpacing {
    let of = |key: &str, profile: f64| match px(key) {
        None => profile,
        Some(v) => js_max(0.0, v),
    };
    let node = of("nodeSpacing", b.spacing.0);
    let rank = of("rankSpacing", b.spacing.1);
    LayoutSpacing {
        node,
        rank: if min_rank > 0.0 {
            js_max(rank, min_rank)
        } else {
            rank
        },
        edge: b.spacing.2,
    }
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
