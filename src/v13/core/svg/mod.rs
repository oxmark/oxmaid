//! SVG output: `packages/core/src/svg` (escaping, number formatting, paths, the style
//! allow-list's value checks and the writer).

pub(crate) mod arc;
pub(crate) mod declarations;
pub(crate) mod escape;
pub(crate) mod fragment;
pub(crate) mod path;
pub(crate) mod style;
pub(crate) mod url;
pub(crate) mod writer;

pub(crate) use escape::{esc, esc_attr, js_number, num, to_fixed};
pub(crate) use path::{rotate, scale, translate, PathBuilder};
pub(crate) use writer::{set_attr, Attr, Attrs, SvgWriter};

/// `px()`: a length in px built from a number.
pub(crate) fn px(value: f64) -> String {
    let mut s = num(value);
    s.push_str("px");
    s
}
