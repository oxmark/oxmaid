//! Inline end markers (v12's point, circle and cross heads):
//! `packages/shared/src/svg/arrowheads.ts`.

use crate::v13::core::svg::{Attr, PathBuilder, SvgWriter};
use crate::v13::core::theme::Theme;

/// Arrowhead geometry for one render, from the theme (`Arrowheads`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Arrowheads {
    pub gap: f64,
    pub length: f64,
    pub width: f64,
    pub circle_size: f64,
    pub circle_gap: f64,
    pub cross_size: f64,
    pub cross_gap: f64,
    pub cross_stroke_width: f64,
}

/// `arrowheads(theme)`: the arrowhead variables as numbers.
pub(crate) fn arrowheads(theme: &Theme) -> Arrowheads {
    Arrowheads {
        gap: theme.number("arrowheadGap"),
        length: theme.number("arrowheadLength"),
        width: theme.number("arrowheadWidth"),
        circle_size: theme.number("circleArrowheadSize"),
        circle_gap: theme.number("circleArrowheadGap"),
        cross_size: theme.number("crossArrowheadSize"),
        cross_gap: theme.number("crossArrowheadGap"),
        cross_stroke_width: theme.number("crossArrowheadStrokeWidth"),
    }
}

/// Where a line meets a node outline and the unit direction it travels there (`LineEnd`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LineEnd {
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
}

/// `pointTrim`.
pub(crate) fn point_trim(gap: f64, length: f64) -> f64 {
    gap + crate::v13::core::svg::escape::js_max(0.0, length - 1.0)
}

/// `markerTrim`: how far an end marker of this v12 type shortens the line.
pub(crate) fn marker_trim(kind: &str, g: &Arrowheads) -> f64 {
    match kind {
        "arrow_point" => point_trim(g.gap, g.length),
        "arrow_circle" => g.circle_gap + g.circle_size / 2.0,
        "arrow_cross" => g.cross_gap + g.cross_size / 2.0,
        _ => 0.0,
    }
}

/// `MarkerReach`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MarkerReach {
    pub back: f64,
    pub side: f64,
}

/// `markerReach`: the box an end marker is drawn in.
pub(crate) fn marker_reach(kind: &str, g: &Arrowheads) -> MarkerReach {
    match kind {
        "arrow_point" => MarkerReach {
            back: g.gap + g.length,
            side: g.width / 2.0,
        },
        "arrow_circle" => MarkerReach {
            back: g.circle_gap + g.circle_size,
            side: g.circle_size / 2.0,
        },
        "arrow_cross" => {
            let half = g.cross_size / 2.0 + g.cross_stroke_width / 2.0;
            MarkerReach {
                back: g.cross_gap + g.cross_size / 2.0 + half,
                side: half,
            }
        }
        _ => MarkerReach {
            back: 0.0,
            side: 0.0,
        },
    }
}

/// `MarkerPaint`: the marker's colour as `fill` and the opacities it fades with.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct MarkerPaint<'a> {
    pub fill: Attr<'a>,
    pub opacity: Attr<'a>,
    pub fill_opacity: Attr<'a>,
}

impl<'a> MarkerPaint<'a> {
    /// A paint of one colour.
    pub(crate) fn fill(fill: impl Into<Attr<'a>>) -> Self {
        MarkerPaint {
            fill: fill.into(),
            opacity: Attr::None,
            fill_opacity: Attr::None,
        }
    }
}

/// `marker`: draws a v12 end marker for a line that meets the outline at `end`.
pub(crate) fn marker(
    w: &mut SvgWriter,
    kind: &str,
    end: LineEnd,
    paint: &MarkerPaint<'_>,
    g: &Arrowheads,
    fade: bool,
) {
    let LineEnd { x, y, dx, dy } = end;
    match kind {
        "arrow_point" => {
            let tip_x = x - dx * g.gap;
            let tip_y = y - dy * g.gap;
            let base_x = tip_x - dx * g.length;
            let base_y = tip_y - dy * g.length;
            let across_x = -dy * (g.width / 2.0);
            let across_y = dx * (g.width / 2.0);
            let d = PathBuilder::new()
                .move_to(tip_x, tip_y)
                .line_to(base_x + across_x, base_y + across_y)
                .line_to(base_x - across_x, base_y - across_y)
                .close()
                .done();
            w.leaf(
                "path",
                &[
                    ("class", Attr::Str("marker")),
                    ("d", Attr::Owned(d)),
                    ("fill", paint.fill.clone()),
                    ("opacity", paint.opacity.clone()),
                    ("fill-opacity", paint.fill_opacity.clone()),
                    ("stroke", Attr::Str("none")),
                ],
            );
        }
        "arrow_circle" => {
            let r = g.circle_size / 2.0;
            let back = g.circle_gap + r;
            w.leaf(
                "circle",
                &[
                    ("class", Attr::Str("marker")),
                    ("cx", Attr::Num(x - dx * back)),
                    ("cy", Attr::Num(y - dy * back)),
                    ("r", Attr::Num(r)),
                    ("fill", paint.fill.clone()),
                    ("opacity", paint.opacity.clone()),
                    ("fill-opacity", paint.fill_opacity.clone()),
                    ("stroke", Attr::Str("none")),
                ],
            );
        }
        "arrow_cross" => {
            let half = g.cross_size / 2.0;
            let cx = x - dx * (g.cross_gap + half);
            let cy = y - dy * (g.cross_gap + half);
            let ux = (dx - dy) * half;
            let uy = (dy + dx) * half;
            let vx = (dx + dy) * half;
            let vy = (dy - dx) * half;
            let d = PathBuilder::new()
                .move_to(cx - ux, cy - uy)
                .line_to(cx + ux, cy + uy)
                .move_to(cx - vx, cy - vy)
                .line_to(cx + vx, cy + vy)
                .done();
            if fade {
                w.leaf(
                    "path",
                    &[
                        ("class", Attr::Str("marker")),
                        ("d", Attr::Owned(d)),
                        ("stroke", paint.fill.clone()),
                        ("stroke-width", Attr::Num(g.cross_stroke_width)),
                        ("opacity", paint.opacity.clone()),
                        ("stroke-opacity", paint.fill_opacity.clone()),
                    ],
                );
            } else {
                w.leaf(
                    "path",
                    &[
                        ("class", Attr::Str("marker")),
                        ("d", Attr::Owned(d)),
                        ("stroke", paint.fill.clone()),
                        ("stroke-width", Attr::Num(g.cross_stroke_width)),
                    ],
                );
            }
        }
        _ => {}
    }
}
