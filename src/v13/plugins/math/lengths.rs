//! Lengths in the attributes of MathML: `util/lengths.ts`.

use crate::v13::core::svg::style::is_js_space;

/// `BIGDIMEN`.
pub(super) const BIG: f64 = 1_000_000.0;

/// `length2em`: `size` is what a percentage or a plain number is of, `scale` the scale of the
/// element and `em` the pixels in an em.
pub(super) fn to_em(length: &str, size: f64, scale: f64, em: f64) -> f64 {
    if length.is_empty() {
        return size;
    }
    if let Some(named) = named(length) {
        return named;
    }
    let text = length.trim_start_matches(is_js_space);
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let mut end = usize::from(text.starts_with(['-', '+']));
    let whole = digits(&text[end..]);
    let part = match text[end + whole..].strip_prefix('.') {
        Some(rest) => digits(rest) + 1,
        None => 0,
    };
    end = if whole + part.saturating_sub(1) == 0 {
        0
    } else {
        end + whole + part
    };
    let unit = ["pt", "em", "ex", "mu", "px", "pc", "in", "mm", "cm", "%"]
        .into_iter()
        .find(|unit| text[end..].starts_with(unit));
    let value = if end == 0 {
        1.0
    } else {
        crate::v13::plugins::jsnum::parse_float(&text[..end])
    };
    let px = |unit: f64| value * unit / em / scale;
    match unit {
        Some("px") => px(1.0),
        Some("in") => px(96.0),
        Some("cm") => px(96.0 / 2.54),
        Some("mm") => px(96.0 / 25.4),
        Some("em") => value,
        Some("ex") => value * 0.431,
        Some("pt") => value * (1.0 / 10.0),
        Some("pc") => value * (12.0 / 10.0),
        Some("mu") => value * (1.0 / 18.0),
        Some(_) => value / 100.0 * size,
        None if text.len() == length.len() && end == 0 => size,
        None => value * size,
    }
}

/// `MATHSPACE`.
fn named(name: &str) -> Option<f64> {
    Some(match name {
        "veryverythinmathspace" => 1.0 / 18.0,
        "verythinmathspace" => 2.0 / 18.0,
        "thinmathspace" => 3.0 / 18.0,
        "mediummathspace" => 4.0 / 18.0,
        "thickmathspace" => 5.0 / 18.0,
        "verythickmathspace" => 6.0 / 18.0,
        "veryverythickmathspace" => 7.0 / 18.0,
        "negativeveryverythinmathspace" => -1.0 / 18.0,
        "negativeverythinmathspace" => -2.0 / 18.0,
        "negativethinmathspace" => -3.0 / 18.0,
        "negativemediummathspace" => -4.0 / 18.0,
        "negativethickmathspace" => -5.0 / 18.0,
        "negativeverythickmathspace" => -6.0 / 18.0,
        "negativeveryverythickmathspace" => -7.0 / 18.0,
        "thin" => 0.04,
        "medium" => 0.06,
        "thick" => 0.1,
        "normal" => 1.0,
        "big" => 2.0,
        "small" => std::f64::consts::FRAC_1_SQRT_2,
        "infinity" => BIG,
        _ => return None,
    })
}
