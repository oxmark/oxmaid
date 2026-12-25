//! Approximate text measurement.
//!
//! Mermaid measures text in the browser. There is no font engine here, so the
//! width is estimated from a table of average glyph widths roughly calibrated
//! on Trebuchet MS / Arial. This is deliberately simple and meant to be
//! replaced by real font metrics later.

pub(crate) mod svg_label;
mod trebuchet;
pub(crate) use trebuchet::trebuchet_width;

/// Width of a character, as a fraction of the font size.
fn char_width(c: char) -> f64 {
    match c {
        ' ' => 0.28,
        'i' | 'l' | 'j' | 'I' | '.' | ',' | ';' | ':' | '\'' | '|' | '!' => 0.26,
        'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '-' | '/' => 0.38,
        'm' | 'w' | 'M' | 'W' => 0.85,
        c if c.is_ascii_uppercase() => 0.66,
        c if c.is_ascii_digit() => 0.56,
        c if (c as u32) >= 0x2E80 => 1.0,
        _ => 0.52,
    }
}

/// Estimated width of one line of text, in pixels.
pub fn text_width(line: &str, font_size: f64) -> f64 {
    line.chars().map(char_width).sum::<f64>() * font_size
}

/// Bounding box of a multi-line label.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBox {
    pub width: f64,
    pub height: f64,
    pub lines: Vec<String>,
}

/// Measures a label where `\n` separates lines.
pub fn measure(label: &str, font_size: f64, line_height: f64) -> TextBox {
    let lines: Vec<String> = if label.is_empty() {
        Vec::new()
    } else {
        label.split('\n').map(|l| l.trim().to_string()).collect()
    };
    let width = lines
        .iter()
        .map(|l| text_width(l, font_size))
        .fold(0.0, f64::max);
    let height = lines.len() as f64 * line_height;
    TextBox {
        width,
        height,
        lines,
    }
}

/// Font style of a run of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontStyle {
    #[default]
    Regular,
    Bold,
    Italic,
    /// Bold and italic (`<em><strong>` in an HTML label).
    BoldItalic,
}

/// Width of a line set in Arial, as Chromium lays it out (the fallback for
/// Mermaid's `"Recursive Variable",arial,sans-serif`): glyph advances plus
/// kerning, unrounded.
pub fn arial_width(line: &str, font_size: f64, style: FontStyle) -> f64 {
    let mut run = ArialRun::new(style);
    run.push(line);
    run.width(font_size)
}

/// A line measured as it grows: after each [`Self::push`], [`Self::width`]
/// is the [`arial_width`] of all the text pushed so far.
#[derive(Clone)]
pub(crate) struct ArialRun {
    style: FontStyle,
    units: f64,
    prev: Option<char>,
    fallback: Fallback,
}

impl ArialRun {
    pub(crate) fn new(style: FontStyle) -> Self {
        Self {
            style,
            units: 0.0,
            prev: None,
            fallback: Fallback::default(),
        }
    }

    pub(crate) fn push(&mut self, text: &str) {
        use crate::font_metrics as m;
        let (adv, kern): (&[u16], &[(u8, u8, i16)]) = match self.style {
            FontStyle::Regular => (&m::REGULAR_ADVANCE, &m::REGULAR_KERN),
            FontStyle::Bold => (&m::BOLD_ADVANCE, &m::BOLD_KERN),
            FontStyle::Italic => (&m::ITALIC_ADVANCE, &m::ITALIC_KERN),
            FontStyle::BoldItalic => (
                &crate::font_metrics_extra::BOLD_ITALIC_ADVANCE,
                &crate::font_metrics_extra::BOLD_ITALIC_KERN,
            ),
        };
        for c in text.chars() {
            let code = c as u32;
            self.units += match code.checked_sub(m::FIRST).and_then(|i| adv.get(i as usize)) {
                Some(&a) => f64::from(a),
                None => self.fallback.glyph(code, Face::Sans(self.style)).0,
            };
            if let Some(p) = self.prev {
                if let (Ok(a), Ok(b)) = (u8::try_from(p as u32), u8::try_from(code)) {
                    if let Ok(i) = kern.binary_search_by(|k| (k.0, k.1).cmp(&(a, b))) {
                        self.units += f64::from(kern[i].2);
                    }
                }
            }
            self.prev = Some(c);
        }
    }

    pub(crate) fn width(&self, font_size: f64) -> f64 {
        self.units / 2048.0 * font_size
    }
}

/// Advance, in 2048 em units, of a character beyond the Arial tables, as
/// measured in Chromium with `measureText` at 2048px, one character at a
/// time: from the fallback fonts Chromium picks, else an estimate (about one
/// em for wide scripts, an average glyph for others).
fn measured_advance(code: u32, style: FontStyle) -> f64 {
    use crate::font_metrics_fallback as f;
    let find = |table: &[(u32, u32, f32)]| {
        table
            .binary_search_by(|&(a, z, _)| {
                if z < code {
                    std::cmp::Ordering::Less
                } else if a > code {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .ok()
            .map(|i| f64::from(table[i].2))
    };
    let styled = match style {
        FontStyle::Regular => None,
        FontStyle::Bold | FontStyle::BoldItalic => find(&f::FALLBACK_BOLD),
        FontStyle::Italic => find(&f::FALLBACK_ITALIC),
    };
    styled
        .or_else(|| find(&f::FALLBACK_REGULAR))
        .unwrap_or(if code >= 0x2E80 { 2048.0 } else { 1139.0 })
}

/// Noto Color Emoji, which Chromium draws emoji with: bitmaps of a 109 px em
/// that advance 136 px and span 101 px up and 27 px down from the baseline.
/// Its advance tells emoji apart in the measured tables.
const EMOJI_ADVANCE: f32 = 2048.0 * 136.0 / 109.0;
const EMOJI_INK: [f64; 4] = [
    0.0,
    EMOJI_ADVANCE as f64,
    -2048.0 * 27.0 / 109.0,
    2048.0 * 101.0 / 109.0,
];

/// The face a character beyond the main tables is looked up in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Face {
    /// Liberation Sans (Arial) in a style.
    Sans(FontStyle),
    /// Liberation Serif (Times New Roman).
    Serif,
}

/// The Liberation glyph of `code` past U+024F, from the generated tables:
/// (advance, xMin, xMax, yMin, yMax).
fn liberation_glyph(code: u32, face: Face) -> Option<(u16, i16, i16, i16, i16)> {
    use crate::font_metrics_extra as x;
    let code = u16::try_from(code).ok()?;
    let i = x::EXTRA_CHARS.binary_search(&code).ok()?;
    Some(match face {
        Face::Sans(FontStyle::Regular) => x::SANS_REGULAR[i],
        Face::Sans(FontStyle::Bold) => x::SANS_BOLD[i],
        Face::Sans(FontStyle::Italic) => x::SANS_ITALIC[i],
        Face::Sans(FontStyle::BoldItalic) => x::SANS_BOLD_ITALIC[i],
        Face::Serif => x::SERIF_REGULAR[i],
    })
}

/// Chromium's font fallback along one text node. Characters the font lacks
/// are drawn with a fallback font picked for the first of them, which then
/// draws all the others it has: after a character set in Unifont, the wide
/// scripts that follow are set in Unifont too (one em each).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fallback {
    unifont: bool,
}

impl Fallback {
    /// Advance and ink extents (xMin, xMax, yMin, yMax), in 2048 em units,
    /// of the node's next character when it is beyond the main tables: the
    /// Liberation face's own glyph when it has one, else the fallback
    /// font's (emoji from Noto Color Emoji; other glyphs taken to fill their
    /// advance). Zero-width characters have no ink.
    pub(crate) fn glyph(&mut self, code: u32, face: Face) -> (f64, [f64; 4]) {
        if (0x200B..=0x200D).contains(&code) || code == 0xFEFF {
            return (0.0, [0.0; 4]);
        }
        if let Some((a, x0, x1, y0, y1)) = liberation_glyph(code, face) {
            return (f64::from(a), [x0, x1, y0, y1].map(f64::from));
        }
        let style = match face {
            Face::Sans(style) => style,
            Face::Serif => FontStyle::Regular,
        };
        let advance = measured_advance(code, style);
        if advance == f64::from(EMOJI_ADVANCE) {
            // Emoji are shaped apart, with the emoji font.
            return (advance, EMOJI_INK);
        }
        if self.unifont && (0x2E80..=0xFAFF).contains(&code) {
            return (2048.0, [0.0, 2048.0, 0.0, 0.0]);
        }
        self.unifont |= in_ranges(&crate::font_metrics_extra::UNIFONT_CHARS, code);
        (advance, [0.0, advance, 0.0, 0.0])
    }
}

/// Whether `code` is in one of the sorted inclusive `ranges`.
fn in_ranges(ranges: &[(u32, u32)], code: u32) -> bool {
    ranges
        .binary_search_by(|&(a, z)| {
            if z < code {
                std::cmp::Ordering::Less
            } else if a > code {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Rounds a length up to Chromium's layout unit (1/64 px), as
/// `getBoundingClientRect` reports it.
pub fn layout_units(v: f64) -> f64 {
    (v * 64.0 - 1e-6).ceil() / 64.0
}

/// Font family of an SVG `<text>` measured with `getBBox()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvgFont {
    /// Arial (Liberation Sans): the `sans-serif` default and Mermaid's
    /// `"Recursive Variable",arial,sans-serif` theme font.
    Arial,
    /// Times New Roman (Liberation Serif): a page's default font, which
    /// Mermaid ends up measuring sequence labels with.
    Times,
}

/// Advance width of an SVG text line, as `getBBox().width` reports it.
pub fn svg_text_width(line: &str, font_size: f64, font: SvgFont) -> f64 {
    match font {
        SvgFont::Arial => arial_width(line, font_size, FontStyle::Regular),
        SvgFont::Times => {
            use crate::font_metrics_svg as m;
            let px = font_size / 2048.0;
            let (mut units, mut left, mut right) = (0.0_f64, 0.0_f64, 0.0_f64);
            let mut prev: Option<char> = None;
            let mut fallback = Fallback::default();
            // SVG text drops leading and trailing white space and collapses
            // the rest.
            for c in collapse_white_space(line).chars() {
                let code = c as u32;
                if let Some(p) = prev {
                    if let (Ok(a), Ok(b)) = (u8::try_from(p as u32), u8::try_from(code)) {
                        if let Ok(i) = m::TIMES_KERN.binary_search_by(|k| (k.0, k.1).cmp(&(a, b))) {
                            units += f64::from(m::TIMES_KERN[i].2);
                        }
                    }
                }
                let (advance, x0, x1) = match times_glyph(c) {
                    Some(g) => (f64::from(g.0), f64::from(g.1), f64::from(g.2)),
                    None => {
                        let (a, [x0, x1, ..]) = fallback.glyph(code, Face::Serif);
                        (a, x0, x1)
                    }
                };
                // The ink of each glyph, rounded out to whole pixels, widens
                // the box past the advances.
                if x0 != x1 {
                    let o = units * px;
                    left = left.min(o + (x0 * px).floor());
                    right = right.max(o + (x1 * px).ceil());
                }
                units += advance;
                prev = Some(c);
            }
            // Advances add up exactly and land on a 1/64 px grid.
            let adv = (units * px * 64.0).round() / 64.0;
            adv.max(right) - left
        }
    }
}

/// Times New Roman (advance, xMin, xMax, yMin, yMax) of `c`, in 2048 em units.
fn times_glyph(c: char) -> Option<(u16, i16, i16, i16, i16)> {
    use crate::font_metrics_svg as m;
    let code = c as u32;
    if let Some(i) = code
        .checked_sub(32)
        .filter(|&i| (i as usize) < m::TIMES_ADVANCE.len())
    {
        let i = i as usize;
        let (x0, x1) = m::TIMES_HEXTENT[i];
        let (y0, y1) = m::TIMES_EXTENT[i];
        return Some((m::TIMES_ADVANCE[i], x0, x1, y0, y1));
    }
    m::TIMES_EXTRA
        .binary_search_by_key(&code, |e| e.0)
        .ok()
        .map(|i| {
            let e = m::TIMES_EXTRA[i];
            (e.1, e.2, e.3, e.4, e.5)
        })
}

/// SVG text without `xml:space`: white space runs become one space, and the
/// ends are trimmed.
fn collapse_white_space(line: &str) -> std::borrow::Cow<'_, str> {
    let ws = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r');
    let t = line.trim_matches(ws);
    let mut prev_ws = false;
    if !t.chars().any(|c| {
        let double = ws(c) && (prev_ws || c != ' ');
        prev_ws = ws(c);
        double
    }) {
        return std::borrow::Cow::Borrowed(t);
    }
    let mut out = String::with_capacity(t.len());
    let mut prev_ws = false;
    for c in t.chars() {
        if ws(c) {
            if !prev_ws {
                out.push(' ');
            }
            prev_ws = true;
        } else {
            out.push(c);
            prev_ws = false;
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Height of an SVG text line's bounding box (`getBBox().height`): the font's
/// ascent and descent rounded to pixels, widened by any glyph that reaches
/// past them. A lone space measures 0.
pub fn svg_text_height(line: &str, font_size: f64, font: SvgFont) -> f64 {
    let (top, bottom) = svg_text_extent(line, font_size, font);
    bottom - top
}

/// Top and bottom of an SVG text line's bounding box, relative to the
/// baseline (see [`svg_text_height`]).
pub(crate) fn svg_text_extent(line: &str, font_size: f64, font: SvgFont) -> (f64, f64) {
    use crate::font_metrics_svg as m;
    if !line.is_empty() && line.chars().all(|c| c == ' ') {
        return (0.0, 0.0);
    }
    let (asc, desc, ext) = match font {
        SvgFont::Arial => (m::ARIAL_ASCENT, m::ARIAL_DESCENT, &m::ARIAL_EXTENT),
        SvgFont::Times => (m::TIMES_ASCENT, m::TIMES_DESCENT, &m::TIMES_EXTENT),
    };
    let s = font_size / 2048.0;
    let mut top = -(asc * s).round();
    let mut bottom = (desc * s).round();
    let mut fallback = Fallback::default();
    for c in line.chars() {
        let extent = match font {
            SvgFont::Times => times_glyph(c).map(|g| (g.3, g.4)),
            SvgFont::Arial => (c as u32)
                .checked_sub(32)
                .and_then(|i| ext.get(i as usize))
                .copied(),
        };
        let (y_min, y_max) = match extent {
            Some((y0, y1)) => (f64::from(y0), f64::from(y1)),
            None => {
                let face = match font {
                    SvgFont::Times => Face::Serif,
                    SvgFont::Arial => Face::Sans(FontStyle::Regular),
                };
                let (_, [_, _, y0, y1]) = fallback.glyph(c as u32, face);
                (y0, y1)
            }
        };
        if y_min != 0.0 || y_max != 0.0 {
            top = top.min((-y_max * s).floor());
            bottom = bottom.max((-y_min * s).ceil());
        }
    }
    (top, bottom)
}

/// Mermaid's line break: `<br>`, `<br/>`, `</br>`, `<br />`, any case.
pub(crate) fn split_breaks(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(len) = break_len(&bytes[i..]) {
                out.push(&text[start..i]);
                i += len;
                start = i;
                continue;
            }
        }
        i += 1;
    }
    out.push(&text[start..]);
    out
}

/// Length of a `<\/?br\s*\/?>` match at the start of `b`.
fn break_len(b: &[u8]) -> Option<usize> {
    let mut i = 1;
    if b.get(i) == Some(&b'/') {
        i += 1;
    }
    if !b.get(i..i + 2)?.eq_ignore_ascii_case(b"br") {
        return None;
    }
    i += 2;
    while b
        .get(i)
        .is_some_and(|c| c.is_ascii_whitespace() || *c == 0x0b)
    {
        i += 1;
    }
    if b.get(i) == Some(&b'/') {
        i += 1;
    }
    (b.get(i) == Some(&b'>')).then_some(i + 1)
}

/// Whether the text holds a Mermaid line break.
pub(crate) fn has_breaks(text: &str) -> bool {
    split_breaks(text).len() > 1
}

/// Result of Mermaid's `calculateTextDimensions`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextDims {
    pub width: f64,
    pub height: f64,
    pub line_height: f64,
}

/// Mermaid's `calculateTextDimensions` for SVG text: each line measured in
/// `sans-serif` and in the configured family, widths and heights rounded,
/// the configured family winning unless `sans-serif` is larger on all three.
/// `font` is the family the configured one resolves to.
pub fn text_dimensions(text: &str, font_size: f64, font: SvgFont) -> TextDims {
    if text.is_empty() {
        return TextDims::default();
    }
    let lines = split_breaks(text);
    let measure = |f: SvgFont| {
        let mut d = TextDims::default();
        for line in &lines {
            let line = if line.is_empty() { "\u{200b}" } else { line };
            d.width = d.width.max(svg_text_width(line, font_size, f)).round();
            let h = svg_text_height(line, font_size, f).round();
            d.height += h;
            d.line_height = d.line_height.max(h).round();
        }
        d
    };
    let sans = measure(SvgFont::Arial);
    let own = measure(font);
    if sans.height > own.height && sans.width > own.width && sans.line_height > own.line_height {
        sans
    } else {
        own
    }
}

/// Width of an SVG text line set in Arial (Liberation Sans), as Chromium
/// reports it for `getBBox()` and `getBoundingClientRect()`: the advances
/// (kerning included) rounded up to layout units (1/64 px), widened by each
/// glyph's ink rounded out to whole pixels. White space collapses as in SVG
/// text.
pub(crate) fn arial_bbox_width(line: &str, font_size: f64) -> f64 {
    let (left, right) = arial_bbox_extent(line, font_size);
    right - left
}

/// The horizontal extent of [`arial_bbox_width`] relative to the start of
/// the line, `(left, right)`.
pub(crate) fn arial_bbox_extent(line: &str, font_size: f64) -> (f64, f64) {
    let (left, right, _) = arial_bbox_metrics(line, font_size);
    (left, right)
}

/// [`arial_bbox_extent`], plus the advance of the line (what
/// `getComputedTextLength()` reports).
pub(crate) fn arial_bbox_metrics(line: &str, font_size: f64) -> (f64, f64, f64) {
    use crate::font_metrics as m;
    use crate::font_metrics_svg as s;
    let px = font_size / 2048.0;
    let (mut units, mut left, mut right) = (0.0_f64, 0.0_f64, 0.0_f64);
    let mut prev: Option<char> = None;
    let mut fallback = Fallback::default();
    for c in collapse_white_space(line).chars() {
        let code = c as u32;
        if let Some(p) = prev {
            if let (Ok(a), Ok(b)) = (u8::try_from(p as u32), u8::try_from(code)) {
                if let Ok(i) = m::REGULAR_KERN.binary_search_by(|k| (k.0, k.1).cmp(&(a, b))) {
                    units += f64::from(m::REGULAR_KERN[i].2);
                }
            }
        }
        let i = code.checked_sub(m::FIRST).map(|i| i as usize);
        let (advance, (x0, x1)) = match i.filter(|&i| i < m::REGULAR_ADVANCE.len()) {
            Some(i) => {
                let (x0, x1) = s::ARIAL_HEXTENT[i];
                (
                    f64::from(m::REGULAR_ADVANCE[i]),
                    (f64::from(x0), f64::from(x1)),
                )
            }
            // The `fi` and `fl` ligatures (Mermaid's entity markers use `ﬂ`).
            None if code == 0xFB01 || code == 0xFB02 => (1024.0, (0.0, 0.0)),
            None => {
                let (a, [x0, x1, ..]) = fallback.glyph(code, Face::Sans(FontStyle::Regular));
                (a, (x0, x1))
            }
        };
        if x0 != x1 {
            let o = units * px;
            left = left.min(o + (x0 * px).floor());
            right = right.max(o + (x1 * px).ceil());
        }
        units += advance;
        prev = Some(c);
    }
    (left, layout_units(units * px).max(right), units * px)
}

#[cfg(test)]
mod bbox_tests {
    #[test]
    fn arial_bbox_matches_chromium() {
        for (s, w) in [
            ("Fish", 32.125),
            ("FRIENDS", 74.625),
            ("Sleep", 43.484375),
            ("Dog", 31.1875),
            ("Cat", 26.7314453125),
            ("Ice-Hockey", 85.52490234375),
            ("Bandy", 48.70263671875),
        ] {
            assert_eq!(super::arial_bbox_width(s, 17.0), w, "{s}");
        }
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::{arial_width, layout_units, FontStyle};

    #[test]
    fn fallback_widths_match_chromium() {
        for (s, style, w) in [
            ("hẽ😀", FontStyle::Bold, 33.8125),
            ("ζ", FontStyle::Regular, 6.1875),
            ("ζ", FontStyle::Italic, 6.5),
            ("ぼ", FontStyle::Regular, 14.328125),
            ("➕", FontStyle::Regular, 17.46875),
            ("testẽζ➕Ø😀㌕ぼ", FontStyle::BoldItalic, 113.40625),
        ] {
            assert_eq!(layout_units(arial_width(s, 14.0, style)), w, "{s}");
        }
    }
}

#[cfg(test)]
mod extra_glyph_tests {
    use super::{arial_bbox_width, svg_text_height, svg_text_width, SvgFont};

    #[test]
    fn glyphs_past_latin_match_chromium() {
        // getBBox() at 16px: Liberation glyphs, Noto Color Emoji, and ぼ
        // set in Unifont after ㌕.
        let s = "_**testẽζ➕Ø😀㌕ぼ**_";
        for (w, font) in [
            (169.426_605_224_609_38, SvgFont::Times),
            (170.918_792_724_609_38, SvgFont::Arial),
        ] {
            let got = match font {
                SvgFont::Times => svg_text_width(s, 16.0, font),
                SvgFont::Arial => arial_bbox_width(s, 16.0),
            };
            assert!((got - w).abs() < 1e-4, "{font:?}: {got}");
            assert_eq!(svg_text_height(s, 16.0, font), 19.0, "{font:?}");
        }
        assert_eq!(svg_text_width("ぼ", 16.0, SvgFont::Times), 17.0);
    }
}
