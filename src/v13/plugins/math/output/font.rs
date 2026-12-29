//! MathJax's TeX font: `output/common/FontData.ts` and the data of `mathjax-tex-font`.
//!
//! `font.bin` holds, for each variant in turn, its characters sorted by code, then the outlines.
//! A character is a record of [`RECORD`] bytes: its code, where its outline is (the kind of data
//! in the two highest bits), and seven sizes in thousandths of an em.

use super::font_tables::{DELIMITERS, VARIANTS};
use super::path::Segment;

static DATA: &[u8] = include_bytes!("font.bin");

const RECORD: usize = 22;

/// The directions a character stretches in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    Horizontal,
    Vertical,
}

pub(super) const H: Direction = Direction::Horizontal;
pub(super) const V: Direction = Direction::Vertical;

/// `DelimiterData`.
#[derive(Debug)]
pub(super) struct Delim {
    pub(super) dir: Direction,
    /// The character to draw, 0 for the character itself.
    pub(super) char: u32,
    pub(super) sizes: &'static [f64],
    /// The pieces (first, extender, last, middle), 0 for none, with their variants.
    pub(super) stretch: &'static [(u32, u8)],
    pub(super) hdw: [f64; 3],
    pub(super) hd: Option<[f64; 2]>,
    /// `fullExt`: the height of the extender and of the ends.
    pub(super) ext: Option<[f64; 2]>,
    pub(super) min: f64,
}

#[derive(Debug)]
pub(super) struct Variant {
    pub(super) name: &'static str,
    pub(super) inherits: u8,
    pub(super) copies: u8,
    /// How text the font lacks is drawn.
    pub(super) italic: bool,
    pub(super) bold: bool,
}

pub(super) const NORMAL: u8 = 0;
pub(super) const SMALL_OP: u8 = 14;
pub(super) const LARGE_OP: u8 = 15;
pub(super) const TEX_VARIANT: u8 = 21;

/// `sizeVariants`.
pub(super) const SIZES: [u8; 6] = [NORMAL, SMALL_OP, LARGE_OP, 22, 23, TEX_VARIANT];

/// `FontData.defaultParams`.
pub(super) mod params {
    pub(in super::super) const X_HEIGHT: f64 = 0.442;
    pub(in super::super) const NUM1: f64 = 0.676;
    pub(in super::super) const NUM2: f64 = 0.394;
    pub(in super::super) const NUM3: f64 = 0.444;
    pub(in super::super) const DENOM1: f64 = 0.686;
    pub(in super::super) const DENOM2: f64 = 0.345;
    pub(in super::super) const SUP1: f64 = 0.413;
    pub(in super::super) const SUP2: f64 = 0.363;
    pub(in super::super) const SUP3: f64 = 0.289;
    pub(in super::super) const SUB1: f64 = 0.15;
    pub(in super::super) const SUB2: f64 = 0.247;
    pub(in super::super) const SUP_DROP: f64 = 0.386;
    pub(in super::super) const SUB_DROP: f64 = 0.05;
    pub(in super::super) const AXIS_HEIGHT: f64 = 0.25;
    pub(in super::super) const RULE_THICKNESS: f64 = 0.06;
    pub(in super::super) const BIG_OP_SPACING1: f64 = 0.111;
    pub(in super::super) const BIG_OP_SPACING2: f64 = 0.167;
    pub(in super::super) const BIG_OP_SPACING3: f64 = 0.2;
    pub(in super::super) const BIG_OP_SPACING4: f64 = 0.6;
    pub(in super::super) const BIG_OP_SPACING5: f64 = 0.1;
    pub(in super::super) const SURD_HEIGHT: f64 = 0.06;
    pub(in super::super) const SCRIPT_SPACE: f64 = 0.05;
    pub(in super::super) const NULL_DELIMITER_SPACE: f64 = 0.12;
    pub(in super::super) const DELIMITER_FACTOR: f64 = 901.0;
    pub(in super::super) const DELIMITER_SHORTFALL: f64 = 0.3;
    pub(in super::super) const SEPARATION_FACTOR: f64 = 1.75;
    pub(in super::super) const EXTRA_IC: f64 = 0.033;
    pub(in super::super) const EXTENDER_FACTOR: f64 = 0.333;
}

/// `skewIcFactor`.
pub(super) const SKEW_IC_FACTOR: f64 = 0.75;

/// What draws a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Draw {
    Nothing,
    /// Where its outline is in [`DATA`].
    Outline(u32),
    /// Where the characters it is made of are.
    Characters(u32),
    /// Another character stands for it.
    Other(u32),
}

/// `CharData`, in em.
#[derive(Debug, Clone, Copy)]
pub(super) struct Glyph {
    pub(super) h: f64,
    pub(super) d: f64,
    pub(super) w: f64,
    pub(super) sk: f64,
    pub(super) ic: f64,
    pub(super) dx: f64,
    pub(super) oc: f64,
    pub(super) draw: Draw,
}

/// The variant of this name.
pub(super) fn variant(name: &str) -> Option<u8> {
    VARIANTS
        .iter()
        .position(|v| v.name == name)
        .map(|at| at as u8)
}

pub(super) fn delimiter(c: u32) -> Option<&'static Delim> {
    let at = DELIMITERS.binary_search_by_key(&c, |d| d.0).ok()?;
    Some(&DELIMITERS[at].1)
}

fn word(at: usize) -> u32 {
    DATA.get(at..at + 4)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u32::from_le_bytes)
}

/// The characters a variant defines itself: where they start and how many they are.
fn own(variant: u8) -> (usize, usize) {
    let before: usize = (0..usize::from(variant))
        .map(|v| word(4 * v) as usize)
        .sum();
    let start = 4 * VARIANTS.len() + RECORD * before;
    (start, word(4 * usize::from(variant)) as usize)
}

/// Where the outlines start.
fn outlines() -> usize {
    own(VARIANTS.len() as u8 - 1).0 + RECORD * own(VARIANTS.len() as u8 - 1).1
}

fn find(variant: u8, c: u32) -> Option<usize> {
    let (start, count) = own(variant);
    let (mut low, mut high) = (0, count);
    while low < high {
        let mid = (low + high) / 2;
        let at = start + RECORD * mid;
        match word(at).cmp(&c) {
            std::cmp::Ordering::Equal => return Some(at),
            std::cmp::Ordering::Less => low = mid + 1,
            std::cmp::Ordering::Greater => high = mid,
        }
    }
    None
}

/// `getChar`: the character in a variant, in the one it copies or in those it inherits from.
pub(super) fn glyph(variant: u8, c: u32) -> Option<Glyph> {
    let mut v = variant;
    let at = loop {
        let data = VARIANTS.get(usize::from(v))?;
        if let Some(at) = find(v, c) {
            break at;
        }
        if let Some(at) = VARIANTS
            .get(usize::from(data.copies))
            .and_then(|_| find(data.copies, c))
        {
            break at;
        }
        v = data.inherits;
    };
    let size = |i: usize| {
        let at = at + 8 + 2 * i;
        f64::from(i16::from_le_bytes([DATA[at], DATA[at + 1]])) / 1000.0
    };
    let data = word(at + 4);
    let place = data & 0x3FFF_FFFF;
    Some(Glyph {
        h: size(0),
        d: size(1),
        w: size(2),
        sk: size(3),
        ic: size(4),
        dx: size(5),
        oc: size(6),
        draw: match data >> 30 {
            0 => Draw::Nothing,
            1 => Draw::Outline(place),
            2 => Draw::Characters(place),
            _ => Draw::Other(place),
        },
    })
}

/// `getRemappedChar` of accents.
pub(super) fn accent(c: u32) -> Option<u32> {
    Some(match c {
        0x5E | 0x302 => 0x2C6,
        0x7E | 0x303 => 0x2DC,
        0x300 => 0x2CB,
        0x301 => 0x2CA,
        0x304 => 0x2C9,
        0x306 => 0x2D8,
        0x307 => 0x2D9,
        0x308 => 0xA8,
        0x30A => 0x2DA,
        0x30C => 0x2C7,
        0x2192 => 0x20D7,
        _ => return None,
    })
}

/// A number of up to seven bits a byte, and what follows it.
fn varint(at: &mut usize) -> u32 {
    let mut value = 0;
    for shift in (0..32).step_by(7) {
        let byte = DATA.get(*at).copied().unwrap_or(0);
        *at += 1;
        value |= u32::from(byte & 127) << shift;
        if byte < 128 {
            break;
        }
    }
    value
}

/// The characters another one is made of.
pub(super) fn characters(place: u32) -> &'static str {
    let mut at = outlines() + place as usize;
    let len = varint(&mut at) as usize;
    DATA.get(at..at + len)
        .and_then(|b| std::str::from_utf8(b).ok())
        .unwrap_or("")
}

/// The segments of an outline, in thousandths of an em.
pub(super) fn outline(place: u32) -> Vec<Segment> {
    let mut at = outlines() + place as usize;
    let len = varint(&mut at) as usize;
    let end = at + len;
    let mut out = Vec::with_capacity(len / 5);
    let (mut x, mut y) = (0i32, 0i32);
    let mut point = |at: &mut usize| {
        let mut step = || {
            let n = varint(at);
            (n >> 1) as i32 ^ -((n & 1) as i32)
        };
        x += step();
        y += step();
        (f64::from(x), f64::from(y))
    };
    while at < end {
        let head = DATA[at];
        at += 1;
        for _ in 0..head & 63 {
            out.push(match head >> 6 {
                0 => Segment::Close,
                1 => Segment::Move(point(&mut at)),
                2 => Segment::Line(point(&mut at)),
                _ => Segment::Curve(point(&mut at), point(&mut at), point(&mut at)),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_have_the_places_the_code_names() {
        for (name, at) in [
            ("normal", NORMAL),
            ("-smallop", SMALL_OP),
            ("-largeop", LARGE_OP),
            ("-tex-variant", TEX_VARIANT),
            ("-size3", SIZES[3]),
            ("-size4", SIZES[4]),
        ] {
            assert_eq!(variant(name), Some(at));
        }
        assert_eq!(variant("cursive"), None);
    }

    #[test]
    fn every_character_can_be_drawn() {
        let mut count = 0;
        for v in 0..VARIANTS.len() as u8 {
            let (start, n) = own(v);
            for i in 0..n {
                let at = start + RECORD * i;
                match glyph(v, word(at)).unwrap().draw {
                    Draw::Outline(place) => {
                        let segments = outline(place);
                        if let Some(first) = segments.first() {
                            assert!(matches!(first, Segment::Move(_)));
                            assert_eq!(segments.last(), Some(&Segment::Close));
                        }
                    }
                    Draw::Characters(place) => assert!(!characters(place).is_empty()),
                    Draw::Other(c) => assert!(char::from_u32(c).is_some()),
                    Draw::Nothing => {}
                }
                count += 1;
            }
        }
        assert_eq!(count, 3443);
    }
}
