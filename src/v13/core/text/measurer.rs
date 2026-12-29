//! The table measurer: `packages/core/src/text/{measurer,table,fonts,metrics}.ts`. Widths are
//! sums of integer advance units from the generated font tables (Arimo and Courier New), scaled
//! once, so a slice measures bit for bit as the string cut out.

use std::cell::RefCell;

use super::generated::{FaceRow, ARIMO, COURIER_NEW};
use crate::v13::core::ascii::cell_width;

/// A font at a size, in CSS terms.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FontKey {
    /// A CSS font-family stack.
    pub family: String,
    /// px.
    pub size: f64,
    /// CSS numeric weight; 600 and up is bold.
    pub weight: f64,
}

/// `Style` bits of a text run.
pub(crate) mod style {
    pub(crate) const BOLD: u32 = 1;
    pub(crate) const ITALIC: u32 = 2;
    pub(crate) const MONO: u32 = 4;
    pub(crate) const SUB: u32 = 8;
    pub(crate) const SUP: u32 = 16;
    pub(crate) const UNDERLINE: u32 = 32;
    pub(crate) const STRIKE: u32 = 64;
}

/// Sub- and superscript text is measured at the size divided by this (`SMALLER`).
pub(crate) const SMALLER: f64 = 1.2;

/// Vertical metrics in px at the font size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct VerticalMetrics {
    pub ascent: f64,
    pub descent: f64,
    pub line_height: f64,
}

/// The default font stack (`DEFAULT_FONT_FAMILY`).
#[cfg(test)]
pub(crate) const DEFAULT_FONT_FAMILY: &str =
    "Arimo, Arial, \"Liberation Sans\", Helvetica, sans-serif";

#[derive(Debug)]
struct Face {
    row: &'static FaceRow,
    /// The mean a–z advance of regular and of bold text (`other`).
    other: [u16; 2],
}

impl Face {
    const fn new(row: &'static FaceRow) -> Self {
        Self {
            row,
            other: [mean_lower(&row.3), mean_lower(&row.4)],
        }
    }
}

const fn mean_lower(table: &[u16; 191]) -> u16 {
    let mut sum = 0u32;
    let mut c = 0x61;
    while c <= 0x7a {
        sum += table[c - 0x20] as u32;
        c += 1;
    }
    // Math.round(sum / 26)
    ((sum * 2 + 26) / 52) as u16
}

static SANS: Face = Face::new(&ARIMO);
static MONO_FACE: Face = Face::new(&COURIER_NEW);

/// The built-in face of a lower-case family name, through the aliases (D644, D895).
fn built_in(name: &str) -> Option<&'static Face> {
    match name {
        "arimo" | "arial" | "liberation sans" | "helvetica" => Some(&SANS),
        "courier new" | "courier" | "monospace" | "ui-monospace" | "andale mono"
        | "dejavu sans mono" | "liberation mono" | "menlo" | "monaco" | "pt mono" => {
            Some(&MONO_FACE)
        }
        _ => None,
    }
}

/// `familyNames`: the lower-case names of a font-family stack, without quotes.
pub(crate) fn family_names(stack: &str) -> impl Iterator<Item = String> + '_ {
    stack.split(',').filter_map(|name| {
        let t = name.trim().trim_end_matches(';').trim();
        let t = match t.as_bytes() {
            [q @ (b'"' | b'\''), .., l] if l == q && t.len() >= 2 => t[1..t.len() - 1].trim(),
            _ => t.trim(),
        };
        (!t.is_empty()).then(|| t.to_lowercase())
    })
}

fn face_for(stack: &str) -> &'static Face {
    family_names(stack)
        .find_map(|n| built_in(&n))
        .unwrap_or(&SANS)
}

const ZWJ: u32 = 0x200d;
const VS16: u32 = 0xfe0f;
const KEYCAP: u32 = 0x20e3;

fn is_regional(cp: u32) -> bool {
    (0x1f1e6..=0x1f1ff).contains(&cp)
}
fn is_tone(cp: u32) -> bool {
    (0x1f3fb..=0x1f3ff).contains(&cp)
}
fn is_symbol(cp: u32) -> bool {
    (0x2100..=0x2bff).contains(&cp)
}
fn is_emoji(cp: u32) -> bool {
    ((0x1f000..=0x1ffff).contains(&cp) && !is_regional(cp) && !is_tone(cp)) || is_symbol(cp)
}

fn is_wide(c: u32) -> bool {
    (0x1100..=0x115f).contains(&c)
        || (0x2e80..=0xa4cf).contains(&c)
        || (0xac00..=0xd7a3).contains(&c)
        || (0xf900..=0xfaff).contains(&c)
        || (0xfe30..=0xfe4f).contains(&c)
        || (0xff00..=0xff60).contains(&c)
        || (0xffe0..=0xffe6).contains(&c)
}

fn is_zero_width(c: u32) -> bool {
    c < 0x20
        || (0x7f..0xa0).contains(&c)
        || c == 0xad
        || (0x300..=0x36f).contains(&c)
        || (0x200b..=0x200f).contains(&c)
        || (0xdc00..=0xdfff).contains(&c)
        || (0xfe00..=0xfe0f).contains(&c)
        || c == 0xfeff
}

/// Whether `cp` is drawn with no advance: a zero-width character or an astral tag.
fn no_advance(cp: u32) -> bool {
    if cp > 0xffff {
        cp >> 12 == 0xe0
    } else {
        is_zero_width(cp)
    }
}

fn cp_at(text: &str, i: usize) -> Option<u32> {
    text[i..].chars().next().map(u32::from)
}

fn joins(text: &str, i: usize, end: usize, cp: u32, prev: u32, before_zwj: bool) -> bool {
    if is_tone(cp) {
        return is_emoji(prev);
    }
    if cp == KEYCAP {
        // `end - i` counts UTF-16 units: the key and, maybe, U+FE0F.
        let units: usize = text[i..end].chars().map(char::len_utf16).sum();
        return units == if prev == VS16 { 2 } else { 1 }
            && text[i..].starts_with(|c: char| c.is_ascii_digit() || c == '#' || c == '*');
    }
    if is_emoji(cp) {
        return prev == ZWJ && before_zwj;
    }
    no_advance(cp)
}

/// `glyphEnd`: where the glyph that starts at byte `i` ends within `to`: a code point or a flag,
/// and the marks, tags, keycap, skin tone and ZWJ sequence that join it (D895, D901).
pub(crate) fn glyph_end(text: &str, i: usize, to: usize) -> usize {
    let Some(first) = cp_at(text, i) else {
        return to;
    };
    let mut cp = first;
    let mut end = i + char::from_u32(cp).map_or(1, char::len_utf8);
    if is_regional(cp) && end < to && cp_at(text, end).is_some_and(is_regional) {
        end += 4;
    }
    let mut prev = cp;
    let mut emoji = is_emoji(cp);
    let mut before_zwj = false;
    while end < to {
        let Some(c) = cp_at(text, end) else { break };
        cp = c;
        if !joins(text, i, end, cp, prev, before_zwj) {
            break;
        }
        if cp == ZWJ {
            before_zwj = emoji;
        }
        emoji = is_emoji(cp) || ((is_tone(cp) || (cp == VS16 && prev != VS16)) && emoji);
        end += char::from_u32(cp).map_or(1, char::len_utf8);
        prev = cp;
    }
    end
}

/// The table measurer (`tableMeasurer`): Arimo for every family without a table of its own.
#[derive(Debug, Default)]
pub(crate) struct Measurer {
    /// The last font stack asked for and its face: a render measures most labels in one stack.
    last: RefCell<Option<(String, &'static Face)>>,
    /// Measures in terminal cells, whatever the font (`cellMeasurer`): the size of one.
    cells: Option<(f64, f64)>,
}

impl Measurer {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// `cellMeasurer`: text output's, each line one cell high.
    pub(crate) fn cells() -> Self {
        Self::cells_of((1.0, 1.0))
    }

    /// `cellPxMeasurer`: in cells of `size`, across and down.
    pub(crate) fn cells_of(size: (f64, f64)) -> Self {
        Measurer {
            cells: Some(size),
            ..Self::default()
        }
    }

    fn face(&self, stack: &str) -> &'static Face {
        if let Some((s, f)) = &*self.last.borrow() {
            if s == stack {
                return f;
            }
        }
        let f = face_for(stack);
        *self.last.borrow_mut() = Some((stack.to_string(), f));
        f
    }

    /// The px size a style is measured at: smaller for sub- and superscript. 0 in cells.
    pub(crate) fn size(&self, font: &FontKey, st: u32) -> f64 {
        if self.cells.is_some() {
            0.0
        } else if st & (style::SUB | style::SUP) != 0 {
            font.size / SMALLER
        } else {
            font.size
        }
    }

    /// The advance units of `text` (thousandths of an em), an integer. Cells have none: a
    /// label's lines are measured whole ([`width`](Self::width)).
    pub(crate) fn units(&self, text: &str, font: &FontKey, st: u32) -> f64 {
        if self.cells.is_some() {
            return 0.0;
        }
        let f = self.face(&font.family);
        let bold = usize::from(st & style::BOLD != 0 || font.weight >= 600.0);
        let table = if bold == 1 { &f.row.4 } else { &f.row.3 };
        let other = f.other[bold];
        let mono = st & style::MONO != 0;
        let bytes = text.as_bytes();
        let mut units = 0u64;
        let mut last = 0u64;
        for (i, &b) in bytes.iter().enumerate() {
            if !(0x20..0x7f).contains(&b) {
                let from = if i > 0 { i - 1 } else { i };
                return (units - last + self.glyph_units(table, other, mono, text, from)) as f64;
            }
            last = if mono {
                600
            } else {
                u64::from(table[usize::from(b - 0x20)])
            };
            units += last;
        }
        units as f64
    }

    fn glyph_units(
        &self,
        table: &[u16; 191],
        other: u16,
        mono: bool,
        text: &str,
        from: usize,
    ) -> u64 {
        let wide = if mono { 1200 } else { 1000 };
        let to = text.len();
        let mut units = 0u64;
        let mut i = from;
        while i < to {
            let end = glyph_end(text, i, to);
            let cp = cp_at(text, i).unwrap_or(0);
            let w = char::from_u32(cp).map_or(1, char::len_utf8);
            let next = if end > i + w {
                cp_at(text, i + w).unwrap_or(0)
            } else {
                0
            };
            let mark = if next == VS16 { i + w + 3 } else { i + w };
            if !no_advance(cp) {
                units += if cp > 0xffff
                    || (is_symbol(cp) && (next == VS16 || is_tone(next)))
                    || (mark < end && cp_at(text, mark) == Some(KEYCAP))
                    || is_wide(cp)
                {
                    wide
                } else if mono {
                    600
                } else if cp < 0x7f {
                    u64::from(table[(cp - 0x20) as usize])
                } else if cp <= 0xff {
                    u64::from(table[(cp - 0xa0 + 0x5f) as usize])
                } else {
                    u64::from(other)
                };
            }
            i = end;
        }
        units
    }

    /// The advance width of `text`, in px or cells.
    pub(crate) fn width(&self, text: &str, font: &FontKey, st: u32) -> f64 {
        if let Some((x, _)) = self.cells {
            return cell_width(text) as f64 * x;
        }
        units_width(self.units(text, font, st), self.size(font, st))
    }

    /// Vertical metrics, in px or cells.
    pub(crate) fn metrics(&self, font: &FontKey) -> VerticalMetrics {
        if let Some((_, y)) = self.cells {
            return VerticalMetrics {
                ascent: y,
                descent: 0.0,
                line_height: y,
            };
        }
        let r = self.face(&font.family).row;
        let (a, d, g) = (f64::from(r.0), f64::from(r.1), f64::from(r.2));
        VerticalMetrics {
            ascent: (a * font.size) / 1000.0,
            descent: (d * font.size) / 1000.0,
            line_height: ((a + d + g) * font.size) / 1000.0,
        }
    }
}

/// `unitsWidth`: the px width of `units` advance units at `size` px.
#[inline]
pub(crate) fn units_width(units: f64, size: f64) -> f64 {
    (units * size) / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_with_the_tables() {
        let m = Measurer::new();
        let font = FontKey {
            family: DEFAULT_FONT_FAMILY.into(),
            size: 16.0,
            weight: 400.0,
        };
        // "Hi": H 722 + i 222.
        assert_eq!(m.units("Hi", &font, 0), 944.0);
        assert_eq!(m.width("é", &font, 0), 556.0 * 16.0 / 1000.0);
        assert_eq!(m.units("中", &font, 0), 1000.0);
        assert_eq!(m.metrics(&font).ascent, 905.0 * 16.0 / 1000.0);
    }
}
