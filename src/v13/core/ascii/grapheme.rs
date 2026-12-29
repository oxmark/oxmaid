//! Text width in terminal cells: `packages/core/src/ascii/measurer.ts`. Grapheme clusters
//! follow UAX #29, as `Intl.Segmenter` gives them.

use super::generated::TABLE;

const CONTROL: u16 = 1;
const EXTEND: u16 = 2;
const SPACING: u16 = 3;
const PREPEND: u16 = 4;
const PICTOGRAPHIC: u16 = 5;
const HANGUL_L: u16 = 6;
const HANGUL_V: u16 = 7;
const HANGUL_T: u16 = 8;
const HANGUL_LV: u16 = 9;
const HANGUL_LVT: u16 = 10;
const REGIONAL: u16 = 11;
const ZWJ: u16 = 12;
/// The bits of the cluster class.
const CLASS: u16 = 15;
/// A mark, a control or a format character: no cell of its own.
const ZERO: u16 = 16;
/// Emoji presentation.
const EMOJI: u16 = 32;
/// `InCB=Consonant`, `Linker` and `Extend` (GB9c).
const CONSONANT: u16 = 64;
const LINKER: u16 = 128;
const CONJUNCT_EXTEND: u16 = 256;

fn class_of(c: char) -> u16 {
    let cp = u32::from(c);
    match cp {
        0..=0x1f => return CONTROL | ZERO,
        0x20..=0x7e => return 0,
        0x200d => return ZWJ | ZERO | CONJUNCT_EXTEND,
        0xac00..=0xd7a3 => {
            return if (cp - 0xac00) % 28 == 0 {
                HANGUL_LV
            } else {
                HANGUL_LVT
            }
        }
        0x1f1e6..=0x1f1ff => return REGIONAL | EMOJI,
        _ => {}
    }
    let i = TABLE.partition_point(|&(_, last, _)| last < cp);
    match TABLE.get(i) {
        Some(&(first, _, flags)) if first <= cp => flags,
        _ => 0,
    }
}

/// `WIDE`: East Asian Wide and Fullwidth ranges, by the cluster's first code point.
fn is_wide(c: char) -> bool {
    matches!(u32::from(c),
        0x1100..=0x115f
        | 0x2329..=0x232a
        | 0x2e80..=0x303e
        | 0x3041..=0x33ff
        | 0x3400..=0x4dbf
        | 0x4e00..=0x9fff
        | 0xa000..=0xa4cf
        | 0xa960..=0xa97f
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe10..=0xfe19
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x16fe0..=0x16fe4
        | 0x17000..=0x18cff
        | 0x1b000..=0x1b2ff
        | 0x1f200..=0x1f2ff
        | 0x20000..=0x3fffd)
}

/// `graphemes`: the clusters of a text, each with the cells it takes (0, 1 or 2).
pub(crate) struct Graphemes<'a> {
    text: &'a str,
}

/// The clusters of `text`.
pub(crate) fn graphemes(text: &str) -> Graphemes<'_> {
    Graphemes { text }
}

impl<'a> Iterator for Graphemes<'a> {
    type Item = (&'a str, i64);

    fn next(&mut self) -> Option<(&'a str, i64)> {
        let bytes = self.text.as_bytes();
        let first = *bytes.first()?;
        // Two ASCII characters in a row, or one at the end: a cluster of its own.
        if (0x20..0x7f).contains(&first) && bytes.get(1).is_none_or(u8::is_ascii) {
            let (g, rest) = self.text.split_at(1);
            self.text = rest;
            return Some((g, 1));
        }
        let mut chars = self.text.char_indices();
        let (_, c) = chars.next()?;
        let mut prev = class_of(c);
        let mut zero = prev & ZERO != 0;
        let mut emoji = prev & EMOJI != 0;
        let wide = is_wide(c);
        // An odd number of regional indicators so far, as the cluster starts with one.
        let mut flag = prev & CLASS == REGIONAL;
        let mut pictograph = prev & CLASS == PICTOGRAPHIC;
        // GB9c: 1 after a consonant, 2 once a linker followed it.
        let mut conjunct = u8::from(prev & CONSONANT != 0);
        let mut end = self.text.len();
        for (i, c) in chars {
            let next = class_of(c);
            if breaks(prev, next, flag, pictograph, conjunct == 2) {
                end = i;
                break;
            }
            flag = false;
            let class = next & CLASS;
            // GB11: a pictograph, marks and a joiner.
            pictograph = class == PICTOGRAPHIC || (pictograph && (class == EXTEND || class == ZWJ));
            conjunct = if next & CONSONANT != 0 {
                1
            } else if next & LINKER != 0 && conjunct > 0 {
                2
            } else if next & CONJUNCT_EXTEND != 0 {
                conjunct
            } else {
                0
            };
            zero &= next & ZERO != 0;
            emoji |= next & EMOJI != 0 || c == '\u{fe0f}';
            prev = next;
        }
        let (g, rest) = self.text.split_at(end);
        self.text = rest;
        // A lone U+FE0F is a mark, so it has no width.
        let width = if zero {
            0
        } else if emoji || wide {
            2
        } else {
            1
        };
        Some((g, width))
    }
}

/// Whether a cluster ends between two characters (GB3 to GB999).
fn breaks(prev: u16, next: u16, flag: bool, pictograph: bool, conjunct: bool) -> bool {
    let (p, n) = (prev & CLASS, next & CLASS);
    if p == CONTROL || n == CONTROL {
        // CR LF aside, which no line of text holds.
        return true;
    }
    let joins = match p {
        HANGUL_L => matches!(n, HANGUL_L | HANGUL_V | HANGUL_LV | HANGUL_LVT),
        HANGUL_LV | HANGUL_V => matches!(n, HANGUL_V | HANGUL_T),
        HANGUL_LVT | HANGUL_T => n == HANGUL_T,
        _ => false,
    } || matches!(n, EXTEND | ZWJ | SPACING)
        || p == PREPEND
        || (conjunct && next & CONSONANT != 0)
        || (p == ZWJ && pictograph && n == PICTOGRAPHIC)
        || (p == REGIONAL && n == REGIONAL && flag);
    !joins
}

/// `cellWidth`: the width of one line of text in cells.
pub(crate) fn cell_width(text: &str) -> i64 {
    if text.bytes().all(|b| (0x20..0x7f).contains(&b)) {
        return text.len() as i64;
    }
    graphemes(text).map(|(_, w)| w).sum()
}
