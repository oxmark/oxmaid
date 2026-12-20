//! Colour maths for theme derivation: `packages/core/src/theme/color.ts`. Mixing is CSS
//! Color 5's `color-mix(in srgb, …)` (premultiplied alpha); the HSL steps are khroma's, as v12's
//! themes derived with them (D117, D258).

use super::generated::NAMED;
use crate::v13::core::svg::escape::js_round;
use crate::v13::core::svg::style::js_trim;

/// sRGB channels 0–255 and alpha 0–1, not rounded.
pub(crate) type Rgba = [f64; 4];
/// khroma's HSL channels: hue in degrees (sign kept), saturation and lightness 0–100.
pub(crate) type Hsl = [f64; 3];

/// `Math.min(Math.max(n, 0), max)`, NaN kept.
fn clamp(n: f64, max: f64) -> f64 {
    if n.is_nan() {
        n
    } else {
        n.max(0.0).min(max)
    }
}

fn hex_digits(d: &str) -> Option<Rgba> {
    let full: String = if d.len() < 6 {
        d.chars().flat_map(|c| [c, c]).collect()
    } else {
        d.to_string()
    };
    let at = |i: usize| {
        u8::from_str_radix(&full[2 * i..2 * i + 2], 16)
            .ok()
            .map(f64::from)
    };
    Some([
        at(0)?,
        at(1)?,
        at(2)?,
        if full.len() == 8 { at(3)? / 255.0 } else { 1.0 },
    ])
}

fn named_hex(name: &str) -> Option<u32> {
    let name = name.replace("grey", "gray");
    NAMED
        .binary_search_by(|(n, _)| (*n).cmp(name.as_str()))
        .ok()
        .map(|i| NAMED[i].1)
}

/// `RE_NUM`: `^([+-]?(?:\d{1,10}(?:\.\d{1,10})?|\.\d{1,10}))(%|deg)?$`, as `part()` reads it.
fn part(raw: Option<&str>, full: f64, angle: bool) -> f64 {
    let s = js_trim(raw.unwrap_or(""));
    let b = s.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let int0 = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int = i - int0;
    let mut frac = 0;
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        frac = j - i - 1;
        if frac > 0 {
            i = j;
        }
    }
    if int > 10 || frac > 10 || (int == 0 && frac == 0) {
        return f64::NAN;
    }
    let unit = s[i..].to_ascii_lowercase();
    let n: f64 = s[..i].parse().unwrap_or(f64::NAN);
    match unit.as_str() {
        "" => n,
        "%" if angle => f64::NAN,
        "%" => n / 100.0 * full,
        "deg" if angle => n,
        _ => f64::NAN,
    }
}

/// `hslChannels`: sRGB channels (0–255) of `hue` (twelfths of a turn), `s` and `l` (0–1).
fn hsl_channels(hue: f64, s: f64, l: f64) -> [f64; 3] {
    let k = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|o| {
        let t = (o + hue) % 12.0;
        (l - k * (-1.0f64).max((t - 3.0).min(9.0 - t).min(1.0))) * 255.0
    })
}

/// `parseColor`: a colour's channels, or `None` for what only CSS can compute.
pub(crate) fn parse_color(value: &str) -> Option<Rgba> {
    let v = js_trim(value).to_lowercase();
    if let Some(d) = v.strip_prefix('#') {
        if matches!(d.len(), 3 | 4 | 6 | 8) && d.bytes().all(|b| b.is_ascii_hexdigit()) {
            return hex_digits(d);
        }
        return None;
    }
    if v == "transparent" {
        return Some([0.0, 0.0, 0.0, 0.0]);
    }
    if let Some(n) = named_hex(&v) {
        return hex_digits(&format!("{n:06x}"));
    }
    // `^(rgba?|hsla?)\(([^()]{1,100})\)$`
    let open = v.find('(')?;
    let func = &v[..open];
    if !matches!(func, "rgb" | "rgba" | "hsl" | "hsla") {
        return None;
    }
    let body = v[open + 1..].strip_suffix(')')?;
    let units: usize = body.chars().map(char::len_utf16).sum();
    if body.is_empty() || units > 100 || body.contains(['(', ')']) {
        return None;
    }
    let mut list: Vec<&str>;
    if body.contains(',') {
        list = js_trim(body).split(',').collect();
    } else {
        let mut halves = body.split('/');
        let main = halves.next()?;
        let alpha = halves.next();
        if halves.next().is_some() {
            return None;
        }
        // `split(/\s+/)`: a run of blanks is one separator.
        list = merge_blank_runs(js_trim(main));
        if let Some(a) = alpha {
            list.push(a);
        }
    }
    if list.len() < 3 || list.len() > 4 {
        return None;
    }
    let a = list
        .get(3)
        .map_or(1.0, |x| clamp(part(Some(x), 1.0, false), 1.0));
    let rgb = if func.starts_with("rgb") {
        [0, 1, 2].map(|i| clamp(part(list.get(i).copied(), 255.0, false), 255.0))
    } else {
        let hue = ((part(list.first().copied(), 0.0, true) % 360.0) + 360.0) % 360.0 / 30.0;
        let s = clamp(part(list.get(1).copied(), 1.0, false), 1.0);
        let l = clamp(part(list.get(2).copied(), 1.0, false), 1.0);
        hsl_channels(hue, s, l)
    };
    let out = [rgb[0], rgb[1], rgb[2], a];
    (!out.iter().any(|c| c.is_nan())).then_some(out)
}

fn merge_blank_runs(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices() {
        if crate::v13::core::svg::style::is_js_space(c) {
            if let Some(st) = start.take() {
                out.push(&s[st..i]);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(st) = start {
        out.push(&s[st..]);
    }
    if out.is_empty() {
        out.push("");
    }
    out
}

/// `mixColors`: `color-mix(in srgb, a p, b)`, `p` the weight of `a` (0–1).
pub(crate) fn mix_colors(a: Rgba, b: Rgba, p: f64) -> Rgba {
    let q = 1.0 - p;
    let alpha = a[3] * p + b[3] * q;
    if alpha == 0.0 {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let ch = |i: usize| (a[i] * a[3] * p + b[i] * b[3] * q) / alpha;
    [ch(0), ch(1), ch(2), alpha]
}

fn round10(n: f64) -> f64 {
    js_round(n * 1e10) / 1e10
}

/// `rgbToHsl`: khroma's HSL channels, unrounded.
pub(crate) fn rgb_to_hsl(c: Rgba) -> Hsl {
    let (r, g, b) = (c[0] / 255.0, c[1] / 255.0, c[2] / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    let mut h = 0.0;
    let mut s = 0.0;
    if d > 0.0 {
        s = d / (1.0 - (2.0 * l - 1.0).abs());
        h = if max == r {
            ((g - b) / d + 6.0) % 6.0
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
    }
    [h * 60.0, s * 100.0, l * 100.0]
}

/// `shiftHsl`: hue turned by `dh`, lightness moved by `dl` and clamped, rounded as khroma.
pub(crate) fn shift_hsl(c: Hsl, dh: f64, dl: f64) -> Hsl {
    [
        round10(if dh == 0.0 { c[0] } else { (c[0] + dh) % 360.0 }),
        round10(c[1]),
        round10(clamp(c[2] + dl, 100.0)),
    ]
}

/// `hslToRgb`.
pub(crate) fn hsl_to_rgb(c: Hsl, alpha: f64) -> Rgba {
    let hue = if c[0] < 0.0 {
        (c[0] % 360.0) + 360.0
    } else {
        c[0]
    } / 30.0;
    let [x, y, z] = hsl_channels(hue, c[1] / 100.0, c[2] / 100.0);
    [x, y, z, alpha]
}

/// `khromaRgb`: channels rounded to 10 decimals.
pub(crate) fn khroma_rgb(c: Rgba) -> Rgba {
    [round10(c[0]), round10(c[1]), round10(c[2]), c[3]]
}

/// `adjustChannels`.
pub(crate) fn adjust_channels(c: Rgba, r: f64, g: f64, b: f64) -> Rgba {
    [
        clamp(c[0] + r, 255.0),
        clamp(c[1] + g, 255.0),
        clamp(c[2] + b, 255.0),
        c[3],
    ]
}

/// `invertColor`.
pub(crate) fn invert_color(c: Rgba) -> Rgba {
    [255.0 - c[0], 255.0 - c[1], 255.0 - c[2], c[3]]
}

fn byte(out: &mut String, n: f64) {
    use std::fmt::Write;
    let _ = write!(out, "{:02x}", js_round(clamp(n, 255.0)) as u32);
}

/// `formatColor`: six hex digits, or eight when not opaque.
pub(crate) fn format_color(c: Rgba) -> String {
    let mut s = String::with_capacity(9);
    s.push('#');
    byte(&mut s, c[0]);
    byte(&mut s, c[1]);
    byte(&mut s, c[2]);
    if c[3] < 1.0 {
        byte(&mut s, c[3] * 255.0);
    }
    s
}

fn linear(c: f64) -> f64 {
    let s = c / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        crate::jsmath::pow((s + 0.055) / 1.055, 2.4)
    }
}

/// `luminance`: WCAG 2 relative luminance, alpha ignored.
pub(crate) fn luminance(c: Rgba) -> f64 {
    0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
}

/// `contrastRatio`: 1–21.
pub(crate) fn contrast_ratio(a: Rgba, b: Rgba) -> f64 {
    let la = luminance(a);
    let lb = luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `composite`: `top` over an opaque `bottom`.
pub(crate) fn composite(top: Rgba, bottom: Rgba) -> Rgba {
    let a = top[3];
    [
        top[0] * a + bottom[0] * (1.0 - a),
        top[1] * a + bottom[1] * (1.0 - a),
        top[2] * a + bottom[2] * (1.0 - a),
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats() {
        assert_eq!(parse_color("#fff"), Some([255.0, 255.0, 255.0, 1.0]));
        assert_eq!(parse_color("Grey"), Some([128.0, 128.0, 128.0, 1.0]));
        assert_eq!(parse_color("rgb(1, 2, 3)"), Some([1.0, 2.0, 3.0, 1.0]));
        assert_eq!(parse_color("rgb(1 2 3 / 50%)"), Some([1.0, 2.0, 3.0, 0.5]));
        assert_eq!(format_color([255.0, 0.0, 127.5, 1.0]), "#ff0080");
        assert!(parse_color("oklch(1 2 3)").is_none());
    }
}
