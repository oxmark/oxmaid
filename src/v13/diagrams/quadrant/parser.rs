//! The quadrant lexer and parser. Ports `src/parser/{lexer,parser,styles}.ts` of
//! `@mermaid-js/diagram-quadrant`: v12's `quadrant.jison` lexer rules (first match wins per
//! start condition, ASCII case folding) over the text v12's lexer saw, then the grammar rule
//! for rule. Every error diagnostic is a rejected source.
//!
//! Known gap: the source view's tag-quote conversion and dropped `;` (`sourceView`) are not
//! applied; comments, directives, CR, the leading blanks and entities are.

use std::collections::HashMap;

use super::{QuadrantAxis, QuadrantModel, QuadrantPoint, QuadrantText, Styles};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::core::text::entities::entity_at;
use crate::v13::diagrams::chart_kit::v12_holes;
use crate::{Error, Result};

const PLACEHOLDER_OPEN: &str = "\u{fb02}\u{b0}";
const PLACEHOLDER_DIGITS: &str = "\u{fb02}\u{b0}\u{b0}";
const PLACEHOLDER_CLOSE: &str = "\u{b6}\u{df}";

/// The token kinds (`tokens.ts`), with the lexer's trivia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum T {
    Comment,
    Newline,
    Title,
    TitleValue,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultiline,
    AccDescrMultilineEnd,
    AccDescrMultilineValue,
    XAxis,
    YAxis,
    AxisTextDelimiter,
    Quadrant1,
    Quadrant2,
    Quadrant3,
    Quadrant4,
    ClassDef,
    MdStringStart,
    MdStr,
    MdStringEnd,
    StringStart,
    StringEnd,
    Str,
    ClassMarker,
    ClassName,
    PointStart,
    PointX,
    PointEnd,
    PointComma,
    PointY,
    Quadrant,
    Alpha,
    UnicodeText,
    Colon,
    Plus,
    Comma,
    Equals,
    Mult,
    Brkt,
    Underscore,
    Dot,
    Amp,
    Minus,
    Num,
    Space,
    Semi,
    Punctuation,
    Eof,
    Error,
    /// The end of the stream (`Kind.EOF`).
    End,
}

/// Start conditions of quadrant.jison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum S {
    Initial,
    Title,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    MdString,
    String,
    ClassName,
    PointStart,
    PointX,
    PointY,
}

/// `v12Text`: the body as v12's lexer saw it, with its appended `\n`, and the source offset of
/// each character.
fn v12_text(src: &str, pre: &Preprocessed) -> (Vec<char>, Vec<usize>) {
    let holes = v12_holes(src, pre);
    let from = pre.body_start.min(src.len());
    let mut chars = Vec::with_capacity(src.len() - from + 1);
    let mut at = Vec::with_capacity(src.len() - from + 1);
    let mut h = 0;
    let mut it = src[from..]
        .char_indices()
        .map(|(i, c)| (i + from, c))
        .peekable();
    let mut started = false;
    while let Some((q, c)) = it.next() {
        while h < holes.len() && holes[h].1 <= q {
            h += 1;
        }
        if h < holes.len() && holes[h].0 <= q {
            continue;
        }
        let c = if c == '\r' {
            if it.peek().is_some_and(|&(j, d)| d == '\n' && j == q + 1) {
                it.next();
            }
            '\n'
        } else {
            c
        };
        if !started {
            if is_js_space(c) {
                continue;
            }
            started = true;
        }
        chars.push(c);
        at.push(q);
    }
    // `encodeEntities`: `#name;` and `#123;` as v12's placeholders.
    if chars.contains(&'#') {
        let (mut out, mut out_at) = (Vec::with_capacity(chars.len() + 8), Vec::new());
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '#' {
                let mut j = i + 1;
                while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
                    j += 1;
                }
                if j > i + 1 && chars.get(j) == Some(&';') {
                    let digits = chars[i + 1..j].iter().all(char::is_ascii_digit);
                    let open = if digits {
                        PLACEHOLDER_DIGITS
                    } else {
                        PLACEHOLDER_OPEN
                    };
                    for c in open.chars() {
                        out.push(c);
                        out_at.push(at[i]);
                    }
                    out.extend_from_slice(&chars[i + 1..j]);
                    out_at.extend_from_slice(&at[i + 1..j]);
                    for c in PLACEHOLDER_CLOSE.chars() {
                        out.push(c);
                        out_at.push(at[j]);
                    }
                    i = j + 1;
                    continue;
                }
            }
            out.push(chars[i]);
            out_at.push(at[i]);
            i += 1;
        }
        chars = out;
        at = out_at;
    }
    chars.push('\n');
    at.push(src.len());
    (chars, at)
}

/// `decodePlaceholders`.
fn decode_placeholders(text: &str) -> String {
    if !text.contains('\u{fb02}') && !text.contains(PLACEHOLDER_CLOSE) {
        return text.to_string();
    }
    // `ﬂ°(?!°)(\w+)¶ß` whose name no entity has: `#name;`.
    let mut first = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(PLACEHOLDER_OPEN) {
        first.push_str(&rest[..i]);
        let after = &rest[i + PLACEHOLDER_OPEN.len()..];
        let name_len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        if !after.starts_with('\u{b0}')
            && name_len > 0
            && after[name_len..].starts_with(PLACEHOLDER_CLOSE)
        {
            let name = &after[..name_len];
            if entity_at(&format!("&{name};"), 0, false).is_some() {
                first.push_str(&rest[i..i + PLACEHOLDER_OPEN.len() + name_len]);
                first.push_str(PLACEHOLDER_CLOSE);
            } else {
                first.push('#');
                first.push_str(name);
                first.push(';');
            }
            rest = &after[name_len + PLACEHOLDER_CLOSE.len()..];
            continue;
        }
        first.push_str(PLACEHOLDER_OPEN);
        rest = after;
    }
    first.push_str(rest);
    first
        .replace(PLACEHOLDER_DIGITS, "&#")
        .replace(PLACEHOLDER_OPEN, "&")
        .replace(PLACEHOLDER_CLOSE, ";")
}

#[derive(Debug, Clone, Copy)]
struct Tok {
    kind: T,
    /// Character range in the v12 text.
    s: usize,
    e: usize,
}

/// The lexer's scan over the v12 text.
struct Scan<'a> {
    t: &'a [char],
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_dot_char(c: char) -> bool {
    !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_punctuation(c: char) -> bool {
    matches!(
        c,
        '!' | '"'
            | '#'
            | '$'
            | '%'
            | '&'
            | '\''
            | '*'
            | '+'
            | ','
            | '-'
            | '.'
            | '`'
            | '?'
            | '\\'
            | '_'
            | '/'
    )
}

impl Scan<'_> {
    fn n(&self) -> usize {
        self.t.len()
    }

    fn at(&self, p: usize) -> Option<char> {
        self.t.get(p).copied()
    }

    fn is(&self, p: usize, c: char) -> bool {
        self.at(p) == Some(c)
    }

    /// The case-insensitive `word` (lower case) at `p`.
    fn literal(&self, word: &str, p: usize) -> Option<usize> {
        let mut q = p;
        for w in word.chars() {
            if self.at(q).map(|c| c.to_ascii_lowercase()) != Some(w) {
                return None;
            }
            q += 1;
        }
        Some(q)
    }

    fn while_from(&self, p: usize, f: impl Fn(char) -> bool) -> usize {
        let mut j = p;
        while j < self.n() && f(self.t[j]) {
            j += 1;
        }
        j
    }

    fn spaces(&self, p: usize) -> usize {
        self.while_from(p, |c| c == ' ')
    }

    fn blanks(&self, p: usize) -> usize {
        self.while_from(p, is_js_space)
    }

    fn until(&self, c: char, p: usize) -> usize {
        self.while_from(p, |d| d != c)
    }

    fn line_end(&self, p: usize) -> usize {
        self.until('\n', p)
    }

    fn run(&self, p: usize, f: impl Fn(char) -> bool) -> Option<usize> {
        let j = self.while_from(p, f);
        (j > p).then_some(j)
    }

    fn keyword(&self, word: &str, p: usize) -> Option<usize> {
        let e = self.literal(word, p)?;
        (!self.at(e).is_some_and(is_word)).then_some(e)
    }

    fn word_then(&self, word: &str, c: char, p: usize) -> Option<usize> {
        let e = self.literal(word, p)?;
        let b = self.blanks(e);
        self.is(b, c).then(|| self.blanks(b + 1))
    }

    fn padded(&self, word: &str, p: usize) -> Option<usize> {
        let e = self.literal(word, self.spaces(p))?;
        Some(self.spaces(e))
    }

    fn delimiter(&self, p: usize) -> Option<usize> {
        let s = self.spaces(p);
        let j = self.while_from(s, |c| c == '-');
        (j - s >= 2 && self.is(j, '>')).then(|| self.spaces(j + 1))
    }

    fn spaces_then_dashes(&self, p: usize) -> usize {
        let s = self.spaces(p);
        self.while_from(s, |c| c == '-')
    }

    fn coordinate(&self, p: usize) -> Option<usize> {
        match self.at(p) {
            Some('1') => Some(p + 1),
            Some('0') => {
                if self.at(p + 1).is_some_and(is_dot_char)
                    && self.at(p + 2).is_some_and(|c| c.is_ascii_digit())
                {
                    Some(self.while_from(p + 3, |c| c.is_ascii_digit()))
                } else {
                    Some(p + 1)
                }
            }
            _ => None,
        }
    }

    fn point_start(&self, p: usize) -> Option<usize> {
        let a = self.blanks(p);
        if !self.is(a, ':') {
            return None;
        }
        let b = self.blanks(a + 1);
        self.is(b, '[').then(|| self.blanks(b + 1))
    }

    fn comment(&self, p: usize) -> Option<usize> {
        (self.is(p, '%') && self.is(p + 1, '%') && !self.is(p + 2, '{'))
            .then(|| self.line_end(p + 2))
    }

    fn comment_after(&self, p: usize) -> Option<usize> {
        (p < self.n() && !self.is(p, '}') && self.is(p + 1, '%') && self.is(p + 2, '%'))
            .then(|| self.line_end(p + 3))
    }

    fn any_comment(&self, p: usize) -> Option<usize> {
        (self.is(p, '%') && self.is(p + 1, '%')).then(|| self.line_end(p + 2))
    }

    fn char1(&self, p: usize, c: char) -> Option<usize> {
        self.is(p, c).then_some(p + 1)
    }
}

/// What a rule does to the start-condition stack.
#[derive(Clone, Copy)]
enum A {
    None,
    Begin(S),
    Pop,
    PopBegin(S),
}

/// Rule numbers whose match starts with a blank run (`lead`), for the linear-time skip.
const LEADS: [usize; 8] = [13, 14, 15, 16, 17, 18, 19, 34];
const POINT_START_RULE: usize = 29;

/// Rule `k` at `p`: its end, kind and action.
fn rule(x: &Scan<'_>, k: usize, p: usize) -> Option<(usize, T, A)> {
    use A::{Begin, None as No, Pop, PopBegin};
    Some(match k {
        0 => (x.comment(p)?, T::Comment, No),
        1 => (x.comment_after(p)?, T::Comment, No),
        2 => (x.run(p, |c| c == '\n' || c == '\r')?, T::Newline, No),
        3 => (x.any_comment(p)?, T::Comment, No),
        4 => (x.keyword("title", p)?, T::Title, Begin(S::Title)),
        5 => (x.line_end(p), T::TitleValue, Pop),
        6 => (
            x.word_then("acctitle", ':', p)?,
            T::AccTitle,
            Begin(S::AccTitle),
        ),
        7 => (x.line_end(p), T::AccTitleValue, Pop),
        8 => (
            x.word_then("accdescr", ':', p)?,
            T::AccDescr,
            Begin(S::AccDescr),
        ),
        9 => (x.line_end(p), T::AccDescrValue, Pop),
        10 => (
            x.word_then("accdescr", '{', p)?,
            T::AccDescrMultiline,
            Begin(S::AccDescrMultiline),
        ),
        11 => (x.char1(p, '}')?, T::AccDescrMultilineEnd, Pop),
        12 => (x.until('}', p), T::AccDescrMultilineValue, No),
        13 => (x.padded("x-axis", p)?, T::XAxis, No),
        14 => (x.padded("y-axis", p)?, T::YAxis, No),
        15 => (x.delimiter(p)?, T::AxisTextDelimiter, No),
        16 => (x.padded("quadrant-1", p)?, T::Quadrant1, No),
        17 => (x.padded("quadrant-2", p)?, T::Quadrant2, No),
        18 => (x.padded("quadrant-3", p)?, T::Quadrant3, No),
        19 => (x.padded("quadrant-4", p)?, T::Quadrant4, No),
        20 => (x.keyword("classdef", p)?, T::ClassDef, No),
        21 => (
            (x.is(p, '"') && x.is(p + 1, '`')).then_some(p + 2)?,
            T::MdStringStart,
            Begin(S::MdString),
        ),
        22 => (x.run(p, |c| c != '`' && c != '"')?, T::MdStr, No),
        23 => (
            (x.is(p, '`') && x.is(p + 1, '"')).then_some(p + 2)?,
            T::MdStringEnd,
            Pop,
        ),
        24 => (x.char1(p, '"')?, T::StringStart, Begin(S::String)),
        25 => (x.char1(p, '"')?, T::StringEnd, Pop),
        26 => (x.until('"', p), T::Str, No),
        27 => (
            (x.is(p, ':') && x.is(p + 1, ':') && x.is(p + 2, ':')).then_some(p + 3)?,
            T::ClassMarker,
            Begin(S::ClassName),
        ),
        28 => (x.run(p, is_word)?, T::ClassName, Pop),
        29 => (x.point_start(p)?, T::PointStart, Begin(S::PointStart)),
        30 => (x.coordinate(p)?, T::PointX, Begin(S::PointX)),
        31 => {
            let a = x.blanks(p);
            (x.is(a, ']').then(|| x.spaces(a + 1))?, T::PointEnd, Pop)
        }
        32 => {
            let a = x.blanks(p);
            (
                x.is(a, ',').then(|| x.blanks(a + 1))?,
                T::PointComma,
                PopBegin(S::PointY),
            )
        }
        33 => (x.coordinate(p)?, T::PointY, Pop),
        34 => (x.padded("quadrantchart", p)?, T::Quadrant, No),
        35 => (x.run(p, |c| c.is_ascii_alphabetic())?, T::Alpha, No),
        36 => (x.run(p, |c| c as u32 > 0x7f)?, T::UnicodeText, No),
        37 => (x.char1(p, ':')?, T::Colon, No),
        38 => (x.char1(p, '+')?, T::Plus, No),
        39 => (x.char1(p, ',')?, T::Comma, No),
        40 | 41 => (x.char1(p, '=')?, T::Equals, No),
        42 => (x.char1(p, '*')?, T::Mult, No),
        43 => (x.char1(p, '#')?, T::Brkt, No),
        44 => (x.char1(p, '_')?, T::Underscore, No),
        45 => (x.char1(p, '.')?, T::Dot, No),
        46 => (x.char1(p, '&')?, T::Amp, No),
        47 => (x.char1(p, '-')?, T::Minus, No),
        48 => (x.run(p, |c| c.is_ascii_digit())?, T::Num, No),
        49 => (
            x.at(p).is_some_and(is_js_space).then_some(p + 1)?,
            T::Space,
            No,
        ),
        50 => (x.char1(p, ';')?, T::Semi, No),
        51 => (
            x.at(p).is_some_and(is_punctuation).then_some(p + 1)?,
            T::Punctuation,
            No,
        ),
        52 => ((p == x.n()).then_some(p)?, T::Eof, No),
        _ => return None,
    })
}

const INITIAL_RULES: &[usize] = &[
    0, 1, 2, 3, 4, 6, 8, 10, 13, 14, 15, 16, 17, 18, 19, 20, 21, 24, 27, 29, 34, 35, 36, 37, 38,
    39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52,
];

fn rules_of(s: S) -> &'static [usize] {
    match s {
        S::Initial => INITIAL_RULES,
        S::Title => &[5],
        S::AccTitle => &[7],
        S::AccDescr => &[9],
        S::AccDescrMultiline => &[11, 12],
        S::MdString => &[22, 23],
        S::String => &[25, 26],
        S::ClassName => &[28],
        S::PointStart => &[30, 31],
        S::PointX => &[32],
        S::PointY => &[33],
    }
}

/// `lex`: every step, to the one at the end of the text.
fn lex(text: &[char]) -> Vec<Tok> {
    let x = Scan { t: text };
    let n = x.n();
    let mut out = Vec::with_capacity(n / 3 + 8);
    let mut state = S::Initial;
    let mut stack: Vec<S> = Vec::new();
    let mut failed_to = [0usize; 53];
    let mut p = 0;
    let mut stalled = 0;
    loop {
        let done = p >= n;
        let mut matched = None;
        for &k in rules_of(state) {
            let lead = LEADS.contains(&k) || k == POINT_START_RULE;
            if lead && p < failed_to[k] {
                continue;
            }
            match rule(&x, k, p) {
                Some(m) => {
                    matched = Some(m);
                    break;
                }
                None if lead => {
                    failed_to[k] = match k {
                        15 => x.spaces_then_dashes(p),
                        POINT_START_RULE => x.blanks(p),
                        _ => x.spaces(p),
                    };
                }
                None => {}
            }
        }
        match matched {
            Some((e, kind, action)) => {
                match action {
                    A::None => {}
                    A::Begin(s) => {
                        stack.push(state);
                        state = s;
                    }
                    A::Pop => state = stack.pop().unwrap_or(S::Initial),
                    A::PopBegin(s) => state = s,
                }
                out.push(Tok { kind, s: p, e });
                let mut e = e;
                // A zero-width match leaves the state changed; guard against one that does not.
                if e == p && !done {
                    stalled += 1;
                    if stalled > 4 {
                        out.push(Tok {
                            kind: T::Error,
                            s: p,
                            e: p + 1,
                        });
                        state = S::Initial;
                        stack.clear();
                        e = p + 1;
                        stalled = 0;
                    }
                } else {
                    stalled = 0;
                }
                p = e;
            }
            None if p < n => {
                let e = if text[p] == '\n' { p } else { p + 1 };
                out.push(Tok {
                    kind: T::Error,
                    s: p,
                    e,
                });
                stack.clear();
                state = S::Initial;
                p = e;
            }
            None => {}
        }
        if done {
            break;
        }
    }
    out.push(Tok {
        kind: T::End,
        s: n,
        e: n,
    });
    out
}

/// Glue and comments: trivia to the parser.
fn skipped(k: T) -> bool {
    matches!(
        k,
        T::Comment
            | T::StringStart
            | T::StringEnd
            | T::MdStringStart
            | T::MdStringEnd
            | T::AccDescrMultiline
            | T::AccDescrMultilineEnd
            | T::ClassMarker
            | T::PointComma
            | T::PointEnd
    )
}

fn text_start(k: T) -> bool {
    matches!(
        k,
        T::Punctuation
            | T::Amp
            | T::Num
            | T::Alpha
            | T::Comma
            | T::Plus
            | T::Equals
            | T::Mult
            | T::Dot
            | T::Brkt
            | T::Underscore
            | T::UnicodeText
    )
}

fn label_start(k: T) -> bool {
    text_start(k) || matches!(k, T::Str | T::MdStr)
}

fn text_more(k: T) -> bool {
    text_start(k) || matches!(k, T::Space | T::Minus)
}

fn class_name(k: T) -> bool {
    matches!(
        k,
        T::Alpha
            | T::Num
            | T::Minus
            | T::Comma
            | T::Colon
            | T::Amp
            | T::Brkt
            | T::Mult
            | T::UnicodeText
    )
}

fn style_part(k: T) -> bool {
    matches!(
        k,
        T::Alpha | T::Num | T::Colon | T::Space | T::Brkt | T::Minus
    )
}

fn eol(k: T) -> bool {
    matches!(k, T::Newline | T::Semi | T::Eof)
}

/// `applyStyle`: one trimmed style into `out`, or the message v12 refused it with.
fn apply_style(style: &str, out: &mut Styles) -> std::result::Result<(), String> {
    let s = js_trim(style);
    // `split(/\s*:\s*/)`: the key, and the value up to a further `:`.
    let (key, value) = match s.find(':') {
        None => (s, ""),
        Some(i) => {
            let key = s[..i].trim_end_matches(is_js_space);
            let rest = s[i + 1..].trim_start_matches(is_js_space);
            let v = match rest.find(':') {
                Some(j) => rest[..j].trim_end_matches(is_js_space),
                None => rest,
            };
            (key, v)
        }
    };
    let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
    let hex = |v: &str| {
        let h = v.strip_prefix('#').unwrap_or(v);
        (h.len() == 6 || h.len() == 3) && h.bytes().all(|b| b.is_ascii_hexdigit())
    };
    let int = |v: &str| v.parse::<f64>().unwrap_or(f64::NAN);
    match key {
        "radius" if digits(value) => out.radius = Some(int(value)),
        "color" if hex(value) => out.color = Some(value.to_string()),
        "stroke-color" if hex(value) => out.stroke_color = Some(value.to_string()),
        "stroke-width" if value.strip_suffix("px").is_some_and(digits) => {
            out.stroke_width = Some(int(&value[..value.len() - 2]));
        }
        "radius" | "color" | "stroke-color" | "stroke-width" => {
            return Err(format!("`{key}` has an invalid value `{value}`"))
        }
        "" => return Err("Empty point style".to_string()),
        _ => return Err(format!("`{key}` is not a point style")),
    }
    Ok(())
}

/// `idEscaper()`: `%`, `>`, `@` and `#` percent-encoded.
fn esc(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '>' => out.push_str("%3E"),
            '@' => out.push_str("%40"),
            '#' => out.push_str("%23"),
            _ => out.push(c),
        }
    }
    out
}

/// A parsed label (`QuadrantTextNode`).
struct TextNode {
    text: String,
    markdown: bool,
}

enum Node {
    Header,
    Title(String),
    AccTitle(String),
    AccDescr(String),
    Axis {
        x: bool,
        label: TextNode,
        arrow: bool,
        end: Option<TextNode>,
    },
    Quadrant(usize, TextNode),
    Point {
        name: String,
        label: TextNode,
        class: Option<String>,
        x: String,
        y: String,
        styles: Vec<String>,
    },
    ClassDef(String, Vec<String>),
}

struct Parser<'a> {
    src: &'a str,
    text: &'a [char],
    at: &'a [usize],
    toks: Vec<Tok>,
    pos: usize,
    points: usize,
    max_points: usize,
}

type Step<T> = std::result::Result<T, Error>;

impl<'a> Parser<'a> {
    fn kind(&self) -> T {
        self.toks[self.pos].kind
    }

    fn is(&self, f: impl Fn(T) -> bool) -> bool {
        f(self.kind())
    }

    /// The text of token `i` as v12's lexer read it, placeholders kept.
    fn raw_of(&self, i: usize) -> String {
        let t = self.toks[i];
        let end = t.e.min(self.text.len() - 1);
        if end <= t.s {
            return String::new();
        }
        self.text[t.s..end].iter().collect()
    }

    fn next(&mut self) {
        if self.toks[self.pos].kind == T::End {
            return;
        }
        self.pos += 1;
        while skipped(self.toks[self.pos].kind) {
            self.pos += 1;
        }
    }

    /// Consume the current token; its raw text.
    fn raw(&mut self) -> String {
        let s = self.raw_of(self.pos);
        self.next();
        s
    }

    /// Consume the current token; its value.
    fn take(&mut self) -> String {
        decode_placeholders(&self.raw())
    }

    fn fail<X>(&self, what: &str) -> Step<X> {
        let t = self.toks[self.pos];
        let at = self.at.get(t.s).copied().unwrap_or(self.src.len());
        let found = if t.kind == T::End || t.kind == T::Eof {
            "the end of the text".to_string()
        } else {
            format!("`{}`", self.raw_of(self.pos))
        };
        Err(syntax_error(
            self.src,
            at,
            format!("Expected {what}, found {found}"),
        ))
    }

    fn expect(&mut self, f: impl Fn(T) -> bool, what: &str) -> Step<String> {
        if !self.is(f) {
            return self.fail(what);
        }
        Ok(self.take())
    }

    fn eol(&self) -> Step<()> {
        if self.is(eol) {
            Ok(())
        } else {
            self.fail("a line break or `;`")
        }
    }

    /// The kind after token `i`, comments skipped.
    fn kind_after(&self, i: usize) -> T {
        let mut j = i + 1;
        while j < self.toks.len() - 1 && self.toks[j].kind == T::Comment {
            j += 1;
        }
        self.toks.get(j).map_or(T::End, |t| t.kind)
    }

    fn unclosed(&self, close: T) -> Step<()> {
        if self.kind_after(self.pos) == close {
            return Ok(());
        }
        let at = self.at.get(self.toks[self.pos].s).copied().unwrap_or(0);
        Err(syntax_error(self.src, at, "Unclosed string"))
    }

    /// jison's `text`.
    fn label(&mut self) -> Step<TextNode> {
        let k = self.kind();
        if !label_start(k) {
            return self.fail("a label");
        }
        match k {
            T::Str => self.unclosed(T::StringEnd)?,
            T::MdStr => self.unclosed(T::MdStringEnd)?,
            _ => {}
        }
        let mut text = self.raw();
        while self.is(text_more) {
            text.push_str(&self.raw());
        }
        Ok(TextNode {
            text: decode_placeholders(&text),
            markdown: k == T::MdStr,
        })
    }

    fn styles(&mut self) -> Step<Vec<String>> {
        let mut out = vec![self.style()?];
        while self.kind() == T::Comma {
            self.next();
            out.push(self.style()?);
        }
        Ok(out)
    }

    fn style(&mut self) -> Step<String> {
        let first = self.toks[self.pos].s;
        let mut raw = self.expect(style_part, "a style such as `radius: 10`")?;
        while self.is(style_part) {
            raw.push_str(&self.take());
        }
        let text = js_trim(&raw).to_string();
        if self.is(|k| k == T::Comma || eol(k)) {
            if let Err(msg) = apply_style(&text, &mut Styles::default()) {
                let at = self.at.get(first).copied().unwrap_or(0);
                return Err(syntax_error(self.src, at, msg));
            }
        }
        Ok(text)
    }

    fn header(&mut self) -> Step<Node> {
        while self.kind() == T::Space || self.is(eol) {
            self.next();
        }
        if self.kind() != T::Quadrant {
            return self.fail("`quadrantChart`");
        }
        self.next();
        Ok(Node::Header)
    }

    fn statement(&mut self) -> Step<Node> {
        let k = self.kind();
        match k {
            T::Title | T::AccTitle | T::AccDescr => {
                self.next();
                let text = js_trim(&self.take()).to_string();
                self.eol()?;
                Ok(match k {
                    T::Title => Node::Title(text),
                    T::AccTitle => Node::AccTitle(text),
                    _ => Node::AccDescr(text),
                })
            }
            T::AccDescrMultilineValue => {
                let first = self.pos;
                let text = js_trim(&self.take()).to_string();
                if self.kind_after(first) != T::AccDescrMultilineEnd {
                    let at = self.at.get(self.toks[first].s).copied().unwrap_or(0);
                    return Err(syntax_error(
                        self.src,
                        at,
                        "Unclosed description: the `accDescr {` has no closing `}`",
                    ));
                }
                self.eol()?;
                Ok(Node::AccDescr(text))
            }
            T::XAxis | T::YAxis => {
                self.next();
                let label = self.label()?;
                let mut end = None;
                let mut arrow = false;
                if self.kind() == T::AxisTextDelimiter {
                    arrow = true;
                    self.next();
                    if self.is(label_start) {
                        end = Some(self.label()?);
                    }
                }
                self.eol()?;
                Ok(Node::Axis {
                    x: k == T::XAxis,
                    label,
                    arrow,
                    end,
                })
            }
            T::Quadrant1 | T::Quadrant2 | T::Quadrant3 | T::Quadrant4 => {
                self.next();
                let label = self.label()?;
                self.eol()?;
                let q = match k {
                    T::Quadrant1 => 1,
                    T::Quadrant2 => 2,
                    T::Quadrant3 => 3,
                    _ => 4,
                };
                Ok(Node::Quadrant(q, label))
            }
            T::ClassDef => {
                self.next();
                self.expect(|k| k == T::Space, "a blank and a class name")?;
                let mut name = self.expect(class_name, "a class name")?;
                while self.is(class_name) {
                    name.push_str(&self.take());
                }
                self.expect(|k| k == T::Space, "a blank and styles")?;
                let styles = self.styles()?;
                self.eol()?;
                Ok(Node::ClassDef(name, styles))
            }
            _ if label_start(k) => {
                let label = self.label()?;
                let class = if self.kind() == T::ClassName {
                    Some(self.take())
                } else {
                    None
                };
                self.expect(|k| k == T::PointStart, "`: [x, y]`")?;
                let x = self.expect(|k| k == T::PointX, "a coordinate from 0 to 1")?;
                let y = self.expect(|k| k == T::PointY, "a coordinate from 0 to 1")?;
                let styles = if self.is(style_part) {
                    self.styles()?
                } else {
                    Vec::new()
                };
                self.eol()?;
                self.points += 1;
                if self.points > self.max_points {
                    return Err(limit_error(format!(
                        "The diagram has more than {} points, the limit.",
                        self.max_points
                    )));
                }
                Ok(Node::Point {
                    name: js_trim(&label.text).to_string(),
                    label,
                    class,
                    x,
                    y,
                    styles,
                })
            }
            _ => self.fail("a statement such as `title`, `x-axis`, `quadrant-1` or `classDef`"),
        }
    }

    fn document(&mut self) -> Step<Vec<Node>> {
        let mut nodes = vec![self.header()?];
        loop {
            let k = self.kind();
            if k == T::End {
                break;
            }
            if k == T::Space || eol(k) {
                self.next();
                continue;
            }
            nodes.push(self.statement()?);
        }
        Ok(nodes)
    }
}

/// `label()` of the model: trimmed, with the axis arrow for a trailing `-->`.
fn text_of(t: &TextNode, arrow: bool) -> QuadrantText {
    let text = if arrow {
        format!("{} \u{27f6}", t.text)
    } else {
        t.text.clone()
    };
    QuadrantText {
        text: js_trim(&text).to_string(),
        markdown: t.markdown,
    }
}

fn styles_of(list: &[String]) -> Styles {
    let mut out = Styles::default();
    for s in list {
        let _ = apply_style(s, &mut out);
    }
    out
}

/// `parseQuadrant`, then `buildModel`.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<QuadrantModel> {
    let (text, at) = v12_text(src, pre);
    let toks = lex(&text);
    let mut p = Parser {
        src,
        text: &text,
        at: &at,
        toks,
        pos: 0,
        points: 0,
        max_points: limits.max_nodes,
    };
    while skipped(p.toks[p.pos].kind) {
        p.pos += 1;
    }
    let nodes = p.document()?;
    Ok(build_model(&nodes, pre))
}

fn build_model(nodes: &[Node], pre: &Preprocessed) -> QuadrantModel {
    // The kept statements: the last of each `quadrant-N`, axis, end label and class.
    let mut kept_quadrant = [usize::MAX; 5];
    let mut kept_axis = [usize::MAX; 2];
    let mut kept_end = [usize::MAX; 2];
    let mut kept_class: HashMap<&str, usize> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        match n {
            Node::Quadrant(q, _) => kept_quadrant[*q] = i,
            Node::Axis { x, end, .. } => {
                let a = usize::from(!*x);
                kept_axis[a] = i;
                if end.is_some() {
                    kept_end[a] = i;
                }
            }
            Node::ClassDef(name, _) => {
                kept_class.insert(name.as_str(), i);
            }
            _ => {}
        }
    }
    let mut statements = 0;
    let mut statement = || {
        statements += 1;
        format!("st:{statements}")
    };
    let mut seen: HashMap<&str, u32> = HashMap::new();
    let mut m = QuadrantModel::default();
    let mut title: Option<(String, String)> = None;
    let mut axes: [Option<QuadrantAxis>; 2] = [None, None];
    for (i, n) in nodes.iter().enumerate() {
        match n {
            Node::Header => {
                statement();
            }
            Node::Title(t) => title = Some((t.clone(), statement())),
            Node::AccTitle(t) => {
                statement();
                m.acc_title = t.clone();
            }
            Node::AccDescr(t) => {
                statement();
                m.acc_descr = collapse_indents(t);
            }
            Node::Quadrant(q, label) => {
                if kept_quadrant[*q] == i {
                    m.quadrants[q - 1] = Some((format!("q:{q}"), text_of(label, false)));
                } else {
                    statement();
                }
            }
            Node::Axis {
                x,
                label,
                arrow,
                end,
            } => {
                let a = usize::from(!*x);
                if kept_axis[a] != i {
                    statement();
                }
                if end.is_some() && kept_end[a] != i {
                    statement();
                }
                let name = if *x { "x" } else { "y" };
                let axis = axes[a].get_or_insert_with(|| QuadrantAxis {
                    ast: format!("ax:{name}"),
                    ..QuadrantAxis::default()
                });
                axis.start = Some(text_of(label, *arrow && end.is_none()));
                if let Some(e) = end {
                    axis.end = Some(text_of(e, false));
                }
            }
            Node::Point {
                name,
                label,
                class,
                x,
                y,
                styles,
            } => {
                let count = seen.entry(name).or_insert(0);
                *count += 1;
                let ast = if *count == 1 {
                    format!("pt:{}", esc(name))
                } else {
                    format!("pt:{}@{count}", esc(name))
                };
                m.points.push(QuadrantPoint {
                    ast,
                    label: text_of(label, false),
                    class_name: class.clone(),
                    x: x.clone(),
                    y: y.clone(),
                    styles: styles_of(styles),
                });
            }
            Node::ClassDef(name, styles) => {
                if kept_class.get(name.as_str()) != Some(&i) {
                    statement();
                }
                m.classes.insert(name.clone(), styles_of(styles));
            }
        }
    }
    match title {
        Some((t, ast)) => {
            m.title = Some(t);
            m.title_ast = Some(ast);
        }
        None => {
            m.title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
        }
    }
    let [x, y] = axes;
    m.x_axis = x;
    m.y_axis = y;
    m
}

/// `.replace(/\n\s+/g, '\n')`.
fn collapse_indents(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        out.push(c);
        if c == '\n' && it.peek().is_some_and(|&d| is_js_space(d)) {
            while it.peek().is_some_and(|&d| is_js_space(d)) {
                it.next();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_placeholders() {
        assert_eq!(
            decode_placeholders("a\u{fb02}\u{b0}amp\u{b6}\u{df}b"),
            "a&amp;b"
        );
        assert_eq!(
            decode_placeholders("\u{fb02}\u{b0}zzzq\u{b6}\u{df}"),
            "#zzzq;"
        );
        assert_eq!(
            decode_placeholders("\u{fb02}\u{b0}\u{b0}35\u{b6}\u{df}"),
            "&#35;"
        );
    }

    #[test]
    fn checks_styles() {
        let mut s = Styles::default();
        assert!(apply_style("radius : 10", &mut s).is_ok());
        assert_eq!(s.radius, Some(10.0));
        assert!(apply_style("color: #f0f", &mut s).is_ok());
        assert!(apply_style("stroke-width: 3px", &mut s).is_ok());
        assert_eq!(s.stroke_width, Some(3.0));
        assert!(apply_style("stroke-width: 3", &mut s).is_err());
        assert!(apply_style("size: 3", &mut s).is_err());
    }
}
