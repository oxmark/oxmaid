//! Lone UTF-16 surrogates: a JavaScript string holds one (`"\ud800"`), a Rust string cannot,
//! so it is kept as a char of plane 16's private use area.

/// Where a lone surrogate is kept: `LONE_SURROGATE + (unit - 0xD800)`.
const LONE_SURROGATE: u32 = 0x10_0000;

/// The char that stands for the surrogate `unit` (`0xD800..=0xDFFF`).
pub(crate) fn surrogate_char(unit: u32) -> char {
    char::from_u32(LONE_SURROGATE + unit.wrapping_sub(0xD800) % 0x800).unwrap_or('\u{fffd}')
}

/// The lone surrogate unit a char stands for, if it is one of [`surrogate_char`]'s.
pub(crate) fn lone_surrogate(c: char) -> Option<u32> {
    let c = c as u32;
    (LONE_SURROGATE..LONE_SURROGATE + 0x800)
        .contains(&c)
        .then(|| c - LONE_SURROGATE + 0xD800)
}

/// `s` with each high surrogate and the low one after it as the character they make.
pub(crate) fn join_surrogates(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        let high = lone_surrogate(c).filter(|u| *u < 0xDC00);
        let low = it
            .peek()
            .and_then(|&n| lone_surrogate(n))
            .filter(|u| *u >= 0xDC00);
        if let (Some(h), Some(l)) = (high, low) {
            it.next();
            let joined = 0x10000 + ((h - 0xD800) << 10) + (l - 0xDC00);
            out.push(char::from_u32(joined).unwrap_or('\u{fffd}'));
        } else {
            out.push(c);
        }
    }
    out
}
