//! HTML character references in label text: `packages/core/src/text/entities.ts`.

/// The names core decodes; the first 20 are HTML's legacy names, read without `;` too (D709).
const NAMED: &[(&str, &str)] = &[
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("nbsp", "\u{a0}"),
    ("shy", "\u{ad}"),
    ("copy", "©"),
    ("reg", "®"),
    ("deg", "°"),
    ("plusmn", "±"),
    ("times", "×"),
    ("divide", "÷"),
    ("middot", "·"),
    ("sect", "§"),
    ("para", "¶"),
    ("pound", "£"),
    ("yen", "¥"),
    ("cent", "¢"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("apos", "'"),
    ("trade", "™"),
    ("bull", "•"),
    ("hellip", "…"),
    ("ndash", "–"),
    ("mdash", "—"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("euro", "€"),
    ("larr", "←"),
    ("rarr", "→"),
    ("uarr", "↑"),
    ("darr", "↓"),
    ("harr", "↔"),
    ("rArr", "⇒"),
    ("lArr", "⇐"),
    ("hArr", "⇔"),
    ("ne", "≠"),
    ("le", "≤"),
    ("ge", "≥"),
    ("infin", "∞"),
    ("check", "✓"),
    ("hearts", "♥"),
    ("colon", ":"),
    ("semi", ";"),
    ("vert", "|"),
    ("verbar", "|"),
    ("lpar", "("),
    ("rpar", ")"),
    ("lsqb", "["),
    ("rsqb", "]"),
    ("lcub", "{"),
    ("rcub", "}"),
    ("num", "#"),
    ("excl", "!"),
    ("quest", "?"),
    ("commat", "@"),
    ("equals", "="),
    ("plus", "+"),
    ("comma", ","),
    ("period", "."),
    ("sol", "/"),
    ("bsol", "\\"),
    ("grave", "`"),
    ("lowbar", "_"),
    ("percnt", "%"),
    ("dollar", "$"),
    ("ast", "*"),
];
const LEGACY: usize = 20;

fn named(name: &str, legacy_only: bool) -> Option<&'static str> {
    let list = if legacy_only { &NAMED[..LEGACY] } else { NAMED };
    list.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// `entityAt`: the character reference at byte `at`, decoded as HTML does in text (or as XML,
/// every reference with its `;`, with `xml`), and the bytes it replaces.
pub(crate) fn entity_at(source: &str, at: usize, xml: bool) -> Option<(String, usize)> {
    let b = source.as_bytes();
    if b.get(at) != Some(&b'&') {
        return None;
    }
    let mut i = at + 1;
    enum K {
        Dec,
        Hex,
        Name,
    }
    let kind;
    let start;
    if b.get(i) == Some(&b'#') {
        if matches!(b.get(i + 1), Some(b'x' | b'X'))
            && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            kind = K::Hex;
            i += 2;
            start = i;
            while b.get(i).is_some_and(u8::is_ascii_hexdigit) {
                i += 1;
            }
        } else if b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            kind = K::Dec;
            i += 1;
            start = i;
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        } else {
            return None;
        }
    } else if b.get(i).is_some_and(u8::is_ascii_alphabetic) {
        kind = K::Name;
        start = i;
        while b.get(i).is_some_and(u8::is_ascii_alphanumeric) {
            i += 1;
        }
    } else {
        return None;
    }
    let body = &source[start..i];
    let semi = b.get(i) == Some(&b';');
    let all = i + usize::from(semi) - at;
    if xml && !semi {
        return None;
    }
    match kind {
        K::Name => {
            if semi {
                if let Some(v) = named(body, false) {
                    return Some((v.to_string(), all));
                }
            }
            if xml {
                return None;
            }
            for n in (2..=body.len()).rev() {
                if let Some(v) = named(&body[..n], true) {
                    return Some((v.to_string(), n + 1));
                }
            }
            None
        }
        K::Dec | K::Hex => {
            let radix = if matches!(kind, K::Dec) { 10 } else { 16 };
            // parseInt: a huge number is out of range either way.
            let code = u32::from_str_radix(body.trim_start_matches('0'), radix)
                .ok()
                .or_else(|| body.bytes().all(|c| c == b'0').then_some(0))
                .unwrap_or(u32::MAX);
            let c = (code > 0 && code <= 0x10ffff && !(0xd800..=0xdfff).contains(&code))
                .then(|| char::from_u32(code))
                .flatten()
                .unwrap_or('\u{fffd}');
            Some((c.to_string(), all))
        }
    }
}

fn decode(text: &str, xml: bool) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(p) = text[i..].find('&') {
        let at = i + p;
        out.push_str(&text[i..at]);
        // `/&[#\w]+;?/g`: the reference is decoded inside that match only.
        let b = text.as_bytes();
        let mut end = at + 1;
        while end < b.len() && (b[end] == b'#' || b[end].is_ascii_alphanumeric() || b[end] == b'_')
        {
            end += 1;
        }
        if end == at + 1 {
            out.push('&');
            i = at + 1;
            continue;
        }
        if b.get(end) == Some(&b';') {
            end += 1;
        }
        let m = &text[at..end];
        match entity_at(m, 0, xml) {
            Some((v, n)) => {
                out.push_str(&v);
                out.push_str(&m[n..]);
            }
            None => out.push_str(m),
        }
        i = end;
    }
    out.push_str(&text[i..]);
    out
}

/// `decodeEntities`: every character reference decoded, as HTML text does.
pub(crate) fn decode_entities(text: &str) -> String {
    decode(text, false)
}

/// `decodeXmlEntities`: only references with their `;`.
pub(crate) fn decode_xml_entities(text: &str) -> String {
    decode(text, true)
}
