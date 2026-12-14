//! SVG text labels (`htmlLabels: false`), as Mermaid's `createText` builds
//! them: one `text-outer-tspan` per line and one `text-inner-tspan` per word,
//! measured the way Chromium's `getBBox` reports them for Liberation Sans
//! (the Arial Chromium falls back to).

use crate::text::{arial_width, layout_units, FontStyle};

/// Chromium measures the `em`-positioned lines of a 14px label a hair off
/// whole pixels: the box starts this much lower and is this much shorter.
const EM_SHIFT: f64 = 1.0 / 1_048_576.0;

/// A label laid out as SVG text.
#[derive(Debug, Clone, Default)]
pub(super) struct SvgText {
    /// Words of each line, with their style.
    pub(super) lines: Vec<Vec<(String, FontStyle)>>,
    /// Sum of the first line's tspan advances.
    pub(super) advance: f64,
    /// Ink box, relative to the start of the line and to the text's origin.
    pub(super) left: f64,
    pub(super) width: f64,
    pub(super) top: f64,
    pub(super) height: f64,
}

/// A face's advances, kerning pairs and horizontal ink extents.
type Face<'a> = (&'a [u16], &'a [(u8, u8, i16)], &'a [(i16, i16)]);

/// Horizontal glyph box of one run: (left ink, right edge, advance), where
/// the right edge takes the advance rounded to layout units.
fn run_extent(run: &str, size: f64, style: FontStyle) -> (f64, f64, f64) {
    use crate::font_metrics as m;
    let (advances, kerning, extents): Face = match style {
        FontStyle::Regular => (
            &m::REGULAR_ADVANCE,
            &m::REGULAR_KERN,
            &crate::font_metrics_svg::ARIAL_HEXTENT,
        ),
        FontStyle::Bold | FontStyle::BoldItalic => {
            (&m::BOLD_ADVANCE, &m::BOLD_KERN, &super::ink::BOLD_HEXTENT)
        }
        FontStyle::Italic => (
            &m::ITALIC_ADVANCE,
            &m::ITALIC_KERN,
            &super::ink::ITALIC_HEXTENT,
        ),
    };
    let px = size / 2048.0;
    let (mut units, mut left, mut right) = (0.0_f64, 0.0_f64, 0.0_f64);
    let mut prev: Option<char> = None;
    for c in run.chars() {
        let code = c as u32;
        if let Some(p) = prev {
            if let (Ok(a), Ok(b)) = (u8::try_from(p as u32), u8::try_from(code)) {
                if let Ok(i) = kerning.binary_search_by(|k| (k.0, k.1).cmp(&(a, b))) {
                    units += f64::from(kerning[i].2);
                }
            }
        }
        let i = code.checked_sub(m::FIRST).map(|i| i as usize);
        let (advance, (x0, x1)) = match i.filter(|&i| i < advances.len() && i < extents.len()) {
            Some(i) => (f64::from(advances[i]), extents[i]),
            None if (0x200B..=0x200D).contains(&code) || code == 0xFEFF => (0.0, (0, 0)),
            None if code >= 0x2E80 => (2048.0, (0, 0)),
            None => (1139.0, (0, 0)),
        };
        if x0 != x1 {
            let o = units * px;
            left = left.min(o + (f64::from(x0) * px).floor());
            right = right.max(o + (f64::from(x1) * px).ceil());
        }
        units += advance;
        prev = Some(c);
    }
    let advance = layout_units(arial_width(run, size, style));
    (left, advance.max(right), advance)
}

/// Lays out `lines` (words with their style) at `size`; `bold` sets every
/// word in bold, as an inherited `font-weight: bolder` does.
pub(super) fn layout(lines: Vec<Vec<(String, FontStyle)>>, size: f64, bold: bool) -> SvgText {
    let (mut left, mut right, mut first_advance) = (0.0_f64, 0.0_f64, 0.0);
    for (n, words) in lines.iter().enumerate() {
        let mut x = 0.0;
        for (i, (w, style)) in words.iter().enumerate() {
            let run = if i == 0 { w.clone() } else { format!(" {w}") };
            let style = if bold { FontStyle::Bold } else { *style };
            let (l, r, adv) = run_extent(&run, size, style);
            left = left.min(x + l);
            right = right.max(x + r);
            x += adv;
        }
        if n == 0 {
            first_advance = x;
        }
    }
    // The first line's baseline sits at 1em (its tspan's `y` and `dy`).
    let ascent = (1854.0 * size / 2048.0).round();
    let descent = (434.0 * size / 2048.0).round();
    let rows = lines.len().max(1);
    let shift = if size == 14.0 { EM_SHIFT } else { 0.0 };
    SvgText {
        advance: first_advance,
        left,
        width: right - left,
        top: size - ascent + shift,
        height: ascent + descent + 1.1 * size * (rows - 1) as f64 - shift,
        lines,
    }
}

/// The `<tspan>` rows of a label. `middle` centers them (edge labels);
/// `weight` is the inner tspans' `font-weight` for regular words, and
/// `outer_weight` an optional `font-weight` on each row, and `style` an
/// optional `style` on every tspan.
pub(super) fn tspans(
    t: &SvgText,
    middle: bool,
    weight: &str,
    outer_weight: Option<&str>,
    style: Option<&str>,
) -> String {
    let style_attr = style.map_or(String::new(), |s| {
        let mut a = String::new();
        crate::dom::escape_attr(s, &mut a);
        format!(r#" style="{a}""#)
    });
    let mut out = String::new();
    for (n, words) in t.lines.iter().enumerate() {
        out.push_str(&format!(
            r#"<tspan class="text-outer-tspan row" x="0" y="{}em" dy="1.1em""#,
            crate::dom::js_num(n as f64 * 1.1 - 0.1)
        ));
        if middle {
            out.push_str(r#" text-anchor="middle""#);
        }
        if let Some(w) = outer_weight {
            out.push_str(&format!(r#" font-weight="{w}""#));
        }
        out.push_str(&style_attr);
        out.push('>');
        for (i, (w, style)) in words.iter().enumerate() {
            let fs = if *style == FontStyle::Italic {
                "italic"
            } else {
                "normal"
            };
            let fw = if *style == FontStyle::Bold {
                "bold"
            } else {
                weight
            };
            let mut text = String::new();
            crate::dom::escape_text(if i == 0 { w } else { "" }, &mut text);
            if i > 0 {
                crate::dom::escape_text(&format!(" {w}"), &mut text);
            }
            out.push_str(&format!(
                r#"<tspan font-style="{fs}" class="text-inner-tspan" font-weight="{fw}"{style_attr}>{text}</tspan>"#
            ));
        }
        out.push_str("</tspan>");
    }
    out
}
