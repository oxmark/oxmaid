//! v12's `unknownIcon`: the `#087ebf` square with a white `?` drawn for an icon that cannot be
//! resolved: `packages/shared/src/svg/unknown-icon.ts`.

use crate::v13::core::svg::{scale, Attr, SvgWriter};

/// The side of the square the glyph is drawn in.
pub(crate) const UNKNOWN_ICON_SIZE: f64 = 80.0;

/// Writes v12's unknown-icon glyph, scaled from its 80 px square to `size` when given
/// (`scaledUnknownIcon`; `unknownIcon` when `None`).
pub(crate) fn unknown_icon(w: &mut SvgWriter, size: Option<f64>) {
    match size {
        Some(s) => {
            let t = scale(s / UNKNOWN_ICON_SIZE, s / UNKNOWN_ICON_SIZE);
            w.open("g", &[("transform", Attr::Owned(t))]);
        }
        None => w.open("g", &[]),
    }
    w.leaf(
        "rect",
        &[
            ("width", Attr::Num(UNKNOWN_ICON_SIZE)),
            ("height", Attr::Num(UNKNOWN_ICON_SIZE)),
            ("fill", Attr::Str("#087ebf")),
            ("stroke-width", Attr::Num(0.0)),
        ],
    );
    w.open(
        "text",
        &[
            ("x", Attr::Num(21.16)),
            ("y", Attr::Num(64.67)),
            ("fill", Attr::Str("#fff")),
            ("font-family", Attr::Str("ArialMT, Arial")),
            ("font-size", Attr::Str("67.75px")),
        ],
    );
    w.text("?");
    w.close();
    w.close();
}
