//! Image and icon nodes (`img`, `icon`): the asset box with its label above or below it.
//! Ports `render/assets.ts`. No icons extension is ported: an icon shape draws its frame alone
//! (`ICON_NOT_RENDERED`), or nothing without a form.

use super::parser::FlowVertex;
use super::prepare::NodeView;
use crate::v13::core::svg::url::{check_image_url, SecurityLevel};
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{Attr, SvgWriter};
use crate::v13::shared::shapes::ShapeSize;

const IMG: f64 = 80.0;
const ICON: f64 = 48.0;
const GAP: f64 = 6.0;
const FRAME_GAP: f64 = 8.0;
/// A rounded frame's corner radius (v12's `iconRounded`).
const ROUNDED: f64 = 5.0;

fn asset(v: Option<f64>, fallback: f64) -> f64 {
    match v {
        Some(v) if v > 0.0 && v <= 4000.0 => v,
        _ => fallback,
    }
}

fn framed(v: &FlowVertex) -> bool {
    v.img.is_none() && matches!(v.form.as_deref(), Some("circle" | "square" | "rounded"))
}

/// `frameSize`: the square an icon's frame fills.
fn frame_size(v: &FlowVertex, pad: f64) -> f64 {
    let size = asset(v.asset_height, if v.img.is_some() { IMG } else { ICON });
    if !framed(v) {
        return size;
    }
    (if v.form.as_deref() == Some("circle") {
        size * std::f64::consts::SQRT_2
    } else {
        size
    }) + pad / 2.0
}

/// `assetSize`: the box of an image or icon node.
pub(crate) fn asset_size(v: &FlowVertex, tw: f64, th: f64, pad: f64) -> ShapeSize {
    let aw = asset(v.asset_width, if v.img.is_some() { IMG } else { ICON });
    let ah = frame_size(v, pad);
    let gap = if framed(v) { FRAME_GAP } else { GAP };
    let top = v.pos.as_deref() == Some("t");
    let w = aw.max(if framed(v) { ah } else { 0.0 }).max(tw + 8.0);
    ShapeSize::new(
        w,
        ah + if th > 0.0 { th + gap } else { 0.0 },
        if th > 0.0 {
            (if top { -1.0 } else { 1.0 }) * (ah + gap) / 2.0
        } else {
            0.0
        },
    )
}

/// `assetTop`.
fn asset_top(view: &NodeView<'_>, v: &FlowVertex, size: f64) -> f64 {
    if view.label.height == 0.0 {
        return -size / 2.0;
    }
    if v.pos.as_deref() == Some("t") {
        view.h / 2.0 - size
    } else {
        -view.h / 2.0
    }
}

/// `drawImage`.
pub(crate) fn draw_image(
    w: &mut SvgWriter,
    view: &NodeView<'_>,
    v: &FlowVertex,
    url: &str,
    level: SecurityLevel,
) {
    let aw = asset(v.asset_width, IMG);
    let ah = asset(v.asset_height, IMG);
    let Some(href) = check_image_url(url, level) else {
        return;
    };
    w.leaf(
        "image",
        &[
            ("href", Attr::Owned(href)),
            ("x", Attr::Num(-aw / 2.0)),
            ("y", Attr::Num(asset_top(view, v, ah))),
            ("width", Attr::Num(aw)),
            ("height", Attr::Num(ah)),
            (
                "preserveAspectRatio",
                Attr::Str(if v.constraint.as_deref() == Some("on") {
                    "xMidYMid meet"
                } else {
                    "none"
                }),
            ),
        ],
    );
}

/// `drawIcon` without a glyph: the frame, when the icon has a form.
pub(crate) fn draw_icon(
    w: &mut SvgWriter,
    view: &NodeView<'_>,
    v: &FlowVertex,
    a: &[(&str, Attr<'_>)],
    pad: f64,
) {
    let bx = frame_size(v, pad);
    let top = asset_top(view, v, bx);
    if v.form.as_deref() == Some("circle") {
        let mut attrs: Vec<(&str, Attr<'_>)> = vec![
            ("cy", Attr::Num(top + bx / 2.0)),
            ("r", Attr::Num(bx / 2.0)),
        ];
        for (n, val) in a {
            crate::v13::core::svg::set_attr(&mut attrs, n, val.clone());
        }
        w.outline(OutlineRole::Node, OutlineTag::Circle, &attrs);
    } else if framed(v) {
        let mut attrs: Vec<(&str, Attr<'_>)> = vec![
            ("x", Attr::Num(-bx / 2.0)),
            ("y", Attr::Num(top)),
            ("width", Attr::Num(bx)),
            ("height", Attr::Num(bx)),
            (
                "rx",
                if v.form.as_deref() == Some("rounded") {
                    Attr::Num(ROUNDED)
                } else {
                    Attr::None
                },
            ),
        ];
        for (n, val) in a {
            crate::v13::core::svg::set_attr(&mut attrs, n, val.clone());
        }
        w.outline(OutlineRole::Node, OutlineTag::Rect, &attrs);
    }
}

/// `labelBand`.
fn label_band(view: &NodeView<'_>, v: &FlowVertex, top: f64, bottom: f64) -> Option<(f64, f64)> {
    if view.label.height == 0.0 {
        return None;
    }
    Some(if v.pos.as_deref() == Some("t") {
        (-view.h / 2.0, top)
    } else {
        (bottom, view.h / 2.0)
    })
}

/// `iconInset`: how far an edge end on a side of a framed icon's box moves in to meet the frame.
pub(crate) fn icon_inset(view: &NodeView<'_>, v: &FlowVertex, side: u8, t: f64, pad: f64) -> f64 {
    if !framed(v) {
        return 0.0;
    }
    let bx = frame_size(v, pad);
    let r = bx / 2.0;
    let cy = asset_top(view, v, bx) + r;
    let half = view.h / 2.0;
    let band = label_band(view, v, cy - r, cy + r);
    let circle = v.form.as_deref() == Some("circle");
    let chord = |d: f64| -> Option<f64> {
        if d.abs() > r {
            return None;
        }
        Some(if circle { (r * r - d * d).sqrt() } else { r })
    };
    if side & 1 == 1 {
        let c = chord(t - cy);
        let in_band = band.is_some_and(|(a, b)| t >= a && t <= b);
        return match c {
            Some(c) if !in_band => view.w / 2.0 - c,
            _ => 0.0,
        };
    }
    let mut ys: Vec<f64> = Vec::with_capacity(4);
    if let Some(c) = chord(t) {
        ys.push(cy - c);
        ys.push(cy + c);
    }
    if let Some((a, b)) = band {
        ys.push(a);
        ys.push(b);
    }
    if ys.is_empty() {
        return 0.0;
    }
    if side == 0 {
        ys.iter().copied().fold(f64::INFINITY, f64::min) + half
    } else {
        half - ys.iter().copied().fold(f64::NEG_INFINITY, f64::max)
    }
}
