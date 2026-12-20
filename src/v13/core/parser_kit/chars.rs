//! `core/src/parser-kit/chars.ts` and `word-space.ts`: character classes, on code points.

/// What `charCodeAt` gives past the end of the text: in no class.
pub(crate) const NONE: u32 = u32::MAX;

/// The code point at byte `i` of `b` and its length in bytes; [`NONE`] and 0 past the end, and
/// `(U+FFFD, 1)` on a byte that starts no character (so no class matches it).
pub(crate) fn cp_at(b: &[u8], i: usize) -> (u32, usize) {
    let Some(&c) = b.get(i) else { return (NONE, 0) };
    if c < 0x80 {
        return (u32::from(c), 1);
    }
    let len = match c {
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => return (0xfffd, 1),
    };
    match std::str::from_utf8(b.get(i..i + len).unwrap_or(&[])) {
        Ok(s) => (s.chars().next().map_or(NONE, |ch| ch as u32), len),
        Err(_) => (0xfffd, 1),
    }
}

/// Regex `\s`.
pub(crate) fn is_space(c: u32) -> bool {
    if c < 128 {
        return c == 32 || (9..=13).contains(&c);
    }
    matches!(
        c,
        0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff
    )
}

/// The byte length of the `\s` character at `i`, 0 when there is none.
pub(crate) fn space_len(b: &[u8], i: usize) -> usize {
    match b.get(i) {
        Some(&c) if c < 0x80 => usize::from(c == b' ' || (9..=13).contains(&c)),
        Some(_) => {
            let (c, len) = cp_at(b, i);
            if c >= 0x80 && is_space(c) {
                len
            } else {
                0
            }
        }
        None => 0,
    }
}

/// The end of the run of `\s` from `q`.
pub(crate) fn spaces_end(b: &[u8], mut q: usize) -> usize {
    loop {
        let l = space_len(b, q);
        if l == 0 {
            return q;
        }
        q += l;
    }
}

/// Space or tab.
pub(crate) fn is_blank(c: u32) -> bool {
    c == 32 || c == 9
}

pub(crate) fn is_digit(c: u32) -> bool {
    (48..=57).contains(&c)
}

/// Regex `\w` (ASCII).
pub(crate) fn is_word(c: u32) -> bool {
    c < 128 && ((c as u8).is_ascii_alphanumeric() || c == 95)
}

/// A line terminator: what regex `.` does not match.
pub(crate) fn is_line_end(c: u32) -> bool {
    c == 10 || c == 13 || c == 0x2028 || c == 0x2029
}

/// A non-ASCII letter that v12's `flow.jison` reads as `UNICODE_TEXT`.
pub(crate) fn is_unicode_letter(c: u32) -> bool {
    if !(0xaa..=0xffdc).contains(&c) {
        return false;
    }
    let table = super::letters::LETTERS;
    let k = table.partition_point(|&(_, end)| u32::from(end) < c);
    table
        .get(k)
        .is_some_and(|&(start, _)| u32::from(start) <= c)
}

/// `charTable`: an ASCII class table, each entry the OR of the flags of its classes.
pub(crate) const fn char_table(classes: &[(u8, &[u8])]) -> [u8; 128] {
    let mut table = [0u8; 128];
    let mut k = 0;
    while k < classes.len() {
        let (flag, chars) = classes[k];
        let mut i = 0;
        while i < chars.len() {
            table[chars[i] as usize] |= flag;
            i += 1;
        }
        k += 1;
    }
    table
}

/// `hasClass`.
pub(crate) fn has_class(table: &[u8; 128], c: u32, flags: u8) -> bool {
    c < 128 && table[c as usize] & flags != 0
}
