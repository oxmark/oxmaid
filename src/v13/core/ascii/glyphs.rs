//! Glyph sets and the merging of line glyphs: `packages/core/src/ascii/glyphs.ts` and
//! `directions.ts`.

use crate::v13::core::layout::types::Side;

/// A direction on the grid, clockwise from up, so the opposite of `d` is `(d + 2) % 4`.
pub(crate) type Dir4 = u8;
pub(crate) const UP: Dir4 = 0;
pub(crate) const RIGHT: Dir4 = 1;
pub(crate) const DOWN: Dir4 = 2;
pub(crate) const LEFT: Dir4 = 3;

/// Column step per direction.
pub(crate) const DX: [i64; 4] = [0, 1, 0, -1];
/// Row step per direction.
pub(crate) const DY: [i64; 4] = [-1, 0, 1, 0];

/// `INTO`: the direction from an edge's end cell into the box behind it.
pub(crate) fn into_side(side: Side) -> Dir4 {
    match side {
        Side::Top => DOWN,
        Side::Right => LEFT,
        Side::Bottom => UP,
        Side::Left => RIGHT,
    }
}

/// The direction back the way `d` goes.
pub(crate) fn opposite(d: Dir4) -> Dir4 {
    (d + 2) % 4
}

/// The line glyphs of one stroke style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stroke {
    pub h: char,
    pub v: char,
    pub tl: char,
    pub tr: char,
    pub bl: char,
    pub br: char,
}

/// Four glyphs, by [`Dir4`] (`Sides`, `sideOf`): up, right, down, left.
pub(crate) type Sides = [char; 4];

/// `CardinalityGlyphs`: ER relationship ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CardinalityGlyphs {
    pub bar_h: char,
    pub bar_v: char,
    pub ring: char,
    pub many: Sides,
    pub parent: char,
}

/// `GlyphSet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GlyphSet {
    pub unicode: bool,
    pub solid: Stroke,
    pub dotted: Stroke,
    pub thick: Stroke,
    pub rounded: Stroke,
    pub double: Stroke,
    /// Where an edge leaves a box: the border glyph with a stem pointing that way.
    pub tee: Sides,
    /// Arrowheads, by the direction they point.
    pub head: Sides,
    pub circle: char,
    pub cross: char,
    pub cardinality: CardinalityGlyphs,
}

const fn stroke(g: [char; 6]) -> Stroke {
    Stroke {
        h: g[0],
        v: g[1],
        tl: g[2],
        tr: g[3],
        bl: g[4],
        br: g[5],
    }
}

/// The box-drawing glyph set (the default charset).
pub(crate) static UNICODE: GlyphSet = GlyphSet {
    unicode: true,
    solid: stroke(['─', '│', '┌', '┐', '└', '┘']),
    dotted: stroke(['┄', '┆', '┌', '┐', '└', '┘']),
    thick: stroke(['━', '┃', '┏', '┓', '┗', '┛']),
    rounded: stroke(['─', '│', '╭', '╮', '╰', '╯']),
    double: stroke(['═', '║', '╔', '╗', '╚', '╝']),
    tee: ['┴', '├', '┬', '┤'],
    head: ['▲', '►', '▼', '◄'],
    circle: '●',
    cross: '✕',
    cardinality: CardinalityGlyphs {
        bar_h: '|',
        bar_v: '╪',
        ring: 'o',
        many: ['V', '{', 'Λ', '}'],
        parent: '◇',
    },
};

/// The ASCII glyph set.
pub(crate) static ASCII: GlyphSet = GlyphSet {
    unicode: false,
    solid: stroke(['-', '|', '+', '+', '+', '+']),
    dotted: stroke(['.', ':', '+', '+', '+', '+']),
    thick: stroke(['=', 'I', '+', '+', '+', '+']),
    rounded: stroke(['-', '|', '+', '+', '+', '+']),
    double: stroke(['=', 'I', '+', '+', '+', '+']),
    tee: ['+', '+', '+', '+'],
    head: ['^', '>', 'v', '<'],
    circle: 'o',
    cross: 'x',
    cardinality: CardinalityGlyphs {
        bar_h: '|',
        bar_v: '=',
        ring: 'o',
        many: ['v', '{', '^', '}'],
        parent: '*',
    },
};

/// The glyph whose arms are the index: up·64 + right·16 + down·4 + left, each arm 0 none,
/// 1 light, 2 heavy or 3 double; a space where Unicode has none.
#[rustfmt::skip]
static BOX: [char; 256] = [
    ' ', '╴', '╸', ' ', '╷', '┐', '┑', '╕', '╻', '┒', '┓', ' ', ' ', '╖', ' ', '╗',
    '╶', '─', '╾', ' ', '┌', '┬', '┭', ' ', '┎', '┰', '┱', ' ', '╓', '╥', ' ', ' ',
    '╺', '╼', '━', ' ', '┍', '┮', '┯', ' ', '┏', '┲', '┳', ' ', ' ', ' ', ' ', ' ',
    ' ', ' ', ' ', '═', '╒', ' ', ' ', '╤', ' ', ' ', ' ', ' ', '╔', ' ', ' ', '╦',
    '╵', '┘', '┙', '╛', '│', '┤', '┥', '╡', '╽', '┧', '┪', ' ', ' ', ' ', ' ', ' ',
    '└', '┴', '┵', ' ', '├', '┼', '┽', ' ', '┟', '╁', '╅', ' ', ' ', ' ', ' ', ' ',
    '┕', '┶', '┷', ' ', '┝', '┾', '┿', ' ', '┢', '╆', '╈', ' ', ' ', ' ', ' ', ' ',
    '╘', ' ', ' ', '╧', '╞', ' ', ' ', '╪', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ',
    '╹', '┚', '┛', ' ', '╿', '┦', '┩', ' ', '┃', '┨', '┫', ' ', ' ', ' ', ' ', ' ',
    '┖', '┸', '┹', ' ', '┞', '╀', '╃', ' ', '┠', '╂', '╉', ' ', ' ', ' ', ' ', ' ',
    '┗', '┺', '┻', ' ', '┡', '╄', '╇', ' ', '┣', '╊', '╋', ' ', ' ', ' ', ' ', ' ',
    ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ',
    ' ', '╜', ' ', '╝', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', '║', '╢', ' ', '╣',
    '╙', '╨', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', '╟', '╫', ' ', ' ',
    ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ',
    '╚', ' ', ' ', '╩', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', '╠', ' ', ' ', '╬',
];

/// The arms of a line glyph drawn with the Unicode set.
fn unicode_arms(c: char) -> Option<u8> {
    const H1: u8 = 0x11;
    const V1: u8 = 0x44;
    Some(match c {
        '─' => H1,
        '│' => V1,
        '╭' => 0x14,
        '╮' => 0x05,
        '╰' => 0x50,
        '╯' => 0x41,
        '┄' | '┈' | '╌' => H1,
        '┅' | '┉' | '╍' => H1 * 2,
        '┆' | '┊' | '╎' => V1,
        '┇' | '┋' | '╏' => V1 * 2,
        '\u{2500}'..='\u{257f}' => BOX.iter().position(|&b| b == c)? as u8,
        _ => return None,
    })
}

/// The arms of an ASCII line glyph; `+` stands for any corner, tee or crossing.
fn ascii_arms(c: char) -> Option<u8> {
    Some(match c {
        '-' | '.' => 0x11,
        '=' => 0x22,
        '|' | ':' => 0x44,
        'I' => 0x88,
        '+' => 0x55,
        _ => return None,
    })
}

/// `armOf`: one arm pointing `d`, of `weight` 1 light, 2 heavy or 3 double.
pub(crate) fn arm_of(d: Dir4, weight: u8) -> u8 {
    weight << (6 - 2 * d)
}

/// `glyphFor`: the glyph with the given packed arms, if there is one.
pub(crate) fn glyph_for(arms: u8, set: &GlyphSet) -> Option<char> {
    if set.unicode {
        return Some(BOX[usize::from(arms)]).filter(|&g| g != ' ');
    }
    let vertical = arms & 0xcc != 0;
    let horizontal = arms & 0x33 != 0;
    let heavy = arms & 0xaa != 0;
    match (vertical, horizontal) {
        (true, true) => Some('+'),
        (false, true) => Some(if heavy { '=' } else { '-' }),
        (true, false) => Some(if heavy { 'I' } else { '|' }),
        (false, false) => None,
    }
}

/// `junction`: glyph `b` drawn over glyph `a`. Two line glyphs merge arm by arm, each arm
/// keeping the heavier weight; anything else gives `b`.
pub(crate) fn junction(a: char, b: char) -> char {
    if a == b {
        return a;
    }
    let ascii = ascii_arms(a).is_some() || ascii_arms(b).is_some();
    let (set, arms): (_, fn(char) -> Option<u8>) = if ascii {
        (&ASCII, ascii_arms)
    } else {
        (&UNICODE, unicode_arms)
    };
    let (Some(x), Some(y)) = (arms(a), arms(b)) else {
        return b;
    };
    let mut merged = 0;
    for shift in [0, 2, 4, 6] {
        merged |= ((x >> shift) & 3).max((y >> shift) & 3) << shift;
    }
    glyph_for(merged, set).unwrap_or(b)
}
