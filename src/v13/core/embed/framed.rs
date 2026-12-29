//! An open embedded diagram's frame, the same in every host (`core/src/svg/framed.ts`): the
//! host node's outline, an optional title band, an opaque inset panel and the inner `<svg>` at
//! its natural size.

use super::Drawn;
use crate::v13::core::layout::types::Size;
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::svg::path::translate;
use crate::v13::core::svg::writer::{get_attr, set_attr, OutlineRole, OutlineTag};
use crate::v13::core::svg::{Attr, Attrs, SvgWriter};
use crate::v13::core::text::MeasuredLabel;

/// Space between the host outline and the inset panel.
const INSET: f64 = 8.0;
/// Space above and below the title in its band.
const TITLE_PAD: f64 = 6.0;

/// `radiusPx`: a corner radius given as a number or in `px`, else 0.
fn radius_px(rx: Option<&Attr<'_>>) -> f64 {
    let Some(rx) = rx else { return 0.0 };
    if let Some(n) = rx.as_num() {
        return if n.is_finite() { n } else { 0.0 };
    }
    let Some(s) = rx.as_str() else { return 0.0 };
    // `/^\s*(\d+(?:\.\d+)?)(?:px)?\s*$/i`
    let s = crate::v13::core::svg::style::js_trim(s);
    let n = match s.len().checked_sub(2).and_then(|k| s.get(k..)) {
        Some(unit) if unit.eq_ignore_ascii_case("px") => &s[..s.len() - 2],
        _ => s,
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let ok = match n.split_once('.') {
        Some((a, b)) => digits(a) && digits(b),
        None => digits(n),
    };
    if ok {
        n.parse().unwrap_or(0.0)
    } else {
        0.0
    }
}

/// `titleStrip`: the height of the band of a title `th` high; none for an untitled block.
pub(crate) fn title_strip(th: f64) -> f64 {
    if th > 0.0 {
        th + 2.0 * TITLE_PAD
    } else {
        0.0
    }
}

/// `framedSize`: the box of a block holding `inner`, with its title.
pub(crate) fn framed_size(inner: &Drawn, title: Size) -> Size {
    let strip = title_strip(title.height);
    Size {
        width: js_max(inner.width, title.width) + 2.0 * INSET,
        height: if strip > 0.0 {
            strip + inner.height + INSET
        } else {
            inner.height + 2.0 * INSET
        },
    }
}

/// `drawFramed`: draws the block `size` centred on (0, 0), its outline painted by `frame` and
/// its panel by `panel`. Returns the y of the title's centre.
pub(crate) fn draw_framed<'a>(
    w: &mut SvgWriter,
    size: Size,
    th: f64,
    inner: &Drawn,
    frame: &'a [(&'a str, Attr<'a>)],
    panel: &str,
) -> f64 {
    let Size { width, height } = size;
    let top = -height / 2.0;
    let mut outline: Attrs<'a> = vec![
        ("x", (-width / 2.0).into()),
        ("y", top.into()),
        ("width", width.into()),
        ("height", height.into()),
    ];
    for (name, value) in frame {
        set_attr(&mut outline, name, value.clone());
    }
    w.outline(OutlineRole::Node, OutlineTag::Rect, &outline);
    let s = title_strip(th);
    let panel_top = top + if s > 0.0 { s } else { INSET };
    let panel_width = width - 2.0 * INSET;
    let panel_height = height / 2.0 - INSET - panel_top;
    let panel_rx = js_max(0.0, radius_px(get_attr(frame, "rx")) - INSET);
    if panel_width > 0.0 && panel_height > 0.0 {
        w.leaf(
            "rect",
            &[
                ("class", "embed-panel".into()),
                ("x", (-width / 2.0 + INSET).into()),
                ("y", panel_top.into()),
                ("width", panel_width.into()),
                ("height", panel_height.into()),
                (
                    "rx",
                    if panel_rx > 0.0 {
                        panel_rx.into()
                    } else {
                        Attr::None
                    },
                ),
                ("fill", Attr::Str(panel)),
                ("stroke", "none".into()),
            ],
        );
    }
    w.open(
        "g",
        &[
            ("class", "embedded".into()),
            ("transform", translate(-inner.width / 2.0, panel_top).into()),
        ],
    );
    w.embed(inner);
    w.close();
    top + s / 2.0
}

/// `embedTextSize`: a block's box in cells: a border, the title rows and a divider under them
/// when there is a title, and the inner text with `pad` cells round it. A titled box is tall
/// enough that its middle row, where a sideways edge meets it, is below the divider.
pub(crate) fn embed_text_size(inner: (i64, i64), title: &MeasuredLabel, pad: (f64, f64)) -> Size {
    let strip = if title.width > 0.0 {
        title.lines.len() as f64 + 1.0
    } else {
        0.0
    };
    let height = strip + inner.1 as f64 + 2.0 * (pad.1 + 1.0);
    Size {
        width: js_max(inner.0 as f64, title.width) + 2.0 * (pad.0 + 1.0),
        height: if strip > 0.0 {
            js_max(height, 2.0 * strip + 3.0)
        } else {
            height
        },
    }
}
