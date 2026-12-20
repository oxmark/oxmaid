//! The four railroad parsers.
//!
//! Ports `src/parser/{detect,lexer,parser,notation,convert,tree}.ts` and the notation lexers
//! and parsers (`src/parser/{ir,ebnf,abnf,peg}/*.ts`) of `@mermaid-js/diagram-railroad`. Every
//! error diagnostic of the TypeScript rejects the source here; warnings are dropped.

use std::collections::HashMap;

use super::{Node, NodeKind, Notation, RailroadModel, Rule};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{detect_text, diagram_start, is_space, Preprocessed};
use crate::v13::core::text::decode_entities;
use crate::v13::shared::parser::common_values::{acc_descr_value, acc_title_value, one_line};
use crate::v13::shared::parser::rule::{Scanner, ACC_DESCR, ACC_TITLE, TITLE};
use crate::Result;

// Token kinds.
const EOF: u8 = 0;
const HEADER: u8 = 1;
const K_TITLE: u8 = 2;
const K_ACC_TITLE: u8 = 3;
const K_ACC_DESCR: u8 = 4;
const ID: u8 = 5;
const STRING: u8 = 6;
const EQUALS: u8 = 7;
const SEMI: u8 = 8;
const LPAREN: u8 = 9;
const RPAREN: u8 = 10;
const COMMA: u8 = 11;
const KW_NONTERMINAL: u8 = 12;
const KW_ZERO_OR_MORE: u8 = 13;
const KW_ONE_OR_MORE: u8 = 14;
const KW_SEQUENCE: u8 = 15;
const KW_OPTIONAL: u8 = 16;
const KW_TERMINAL: u8 = 17;
const KW_SPECIAL: u8 = 18;
const KW_CHOICE: u8 = 19;
const DEFINE: u8 = 20;
const PIPE: u8 = 21;
const LBRACKET: u8 = 22;
const RBRACKET: u8 = 23;
const LBRACE: u8 = 24;
const RBRACE: u8 = 25;
const QUESTION: u8 = 26;
const STAR: u8 = 27;
const PLUS: u8 = 28;
const MINUS: u8 = 29;
const SPECIAL: u8 = 30;
const SLASH: u8 = 31;
const NUM_VAL: u8 = 32;
const REPEAT: u8 = 33;
const EXACT_REPEAT: u8 = 34;
const ARROW: u8 = 35;
const AMP: u8 = 36;
const BANG: u8 = 37;
const DOT: u8 = 38;

/// `RAILROAD_HEADERS`, in v12's detector order.
const HEADERS: [(Notation, &str); 4] = [
    (Notation::Ir, "railroad"),
    (Notation::Ebnf, "railroad-ebnf"),
    (Notation::Abnf, "railroad-abnf"),
    (Notation::Peg, "railroad-peg"),
];

/// `matchesHeader`, ASCII letters in either case.
fn matches_header(text: &str, bare: &str) -> bool {
    let starts = |w: &str| {
        text.len() >= w.len()
            && text.as_bytes()[..w.len()]
                .iter()
                .zip(w.bytes())
                .all(|(&c, h)| c == h || (h.is_ascii_lowercase() && c == h - 0x20))
    };
    if starts(&format!("{bare}-beta")) {
        return true;
    }
    if !starts(bare) {
        return false;
    }
    let rest = &text[bare.len()..];
    let next = rest.chars().next();
    !next.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !(bare == "railroad" && rest.starts_with("%%{"))
}

/// `detectRailroad`: the notation the text starts with.
fn notation_of(src: &str, pre: &Preprocessed) -> Option<Notation> {
    let text = detect_text(src, diagram_start(src, pre), pre);
    HEADERS
        .iter()
        .find(|(_, h)| matches_header(&text, h))
        .map(|&(n, _)| n)
}

/// Whether Mermaid 13 detects `src` as a railroad diagram (bare headers and any case too).
pub(crate) fn is_railroad_header(src: &str, pre: &Preprocessed) -> bool {
    notation_of(src, pre).is_some()
}

// --- Lexers ----------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Token {
    kind: u8,
    start: usize,
    end: usize,
}

enum Scan {
    Tok(u8, usize),
    Skip(usize),
}

fn is_id_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_id_part(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-'
}

struct Lexer<'a> {
    s: Scanner<'a>,
    b: &'a [u8],
    seen: bool,
    /// Where a `/*` (`[0]`) or `(*` (`[1]`) comment body never closes from.
    comment_fails: [usize; 2],
}

const IR_KEYWORDS: [(&str, u8); 8] = [
    ("nonterminal", KW_NONTERMINAL),
    ("zeroOrMore", KW_ZERO_OR_MORE),
    ("oneOrMore", KW_ONE_OR_MORE),
    ("sequence", KW_SEQUENCE),
    ("optional", KW_OPTIONAL),
    ("terminal", KW_TERMINAL),
    ("special", KW_SPECIAL),
    ("choice", KW_CHOICE),
];

impl<'a> Lexer<'a> {
    fn at(&self, i: usize) -> u8 {
        self.b.get(i).copied().unwrap_or(0)
    }

    fn header_word(&self, word: &str, p: usize) -> Option<usize> {
        if !self.s.text[p..].starts_with(word) {
            return None;
        }
        let q = p + word.len();
        let rest = &self.s.text[q..];
        let ok =
            rest.is_empty() || rest.starts_with("%%") || rest.chars().next().is_some_and(is_space);
        ok.then_some(q)
    }

    fn header(&self, bare: &str, p: usize) -> Option<Scan> {
        if let Some(e) = self.header_word(&format!("{bare}-beta"), p) {
            return Some(Scan::Tok(HEADER, e));
        }
        if self.seen {
            return None;
        }
        self.header_word(bare, p).map(|e| Scan::Tok(HEADER, e))
    }

    fn id_end(&self, p: usize) -> usize {
        let mut j = p + 1;
        while j < self.b.len() && is_id_part(self.b[j]) {
            j += 1;
        }
        j
    }

    fn line_end(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.b.len() && self.b[j] != b'\n' && self.b[j] != b'\r' {
            j += 1;
        }
        j
    }

    /// `accessibility`, as this lexer's kinds.
    fn accessibility(&self, p: usize) -> Option<Scan> {
        let (k, e) = self.s.accessibility(p)?;
        let kind = match k {
            TITLE => K_TITLE,
            ACC_TITLE => K_ACC_TITLE,
            ACC_DESCR => K_ACC_DESCR,
            _ => return None,
        };
        Some(Scan::Tok(kind, e))
    }

    fn string(&self, p: usize) -> Option<Scan> {
        self.s.string(p).map(|e| Scan::Tok(STRING, e))
    }

    /// Whitespace, YAML (with `yaml`), directives and `%%` comments.
    fn hidden(&self, p: usize, c: u8, yaml: bool) -> Option<Scan> {
        if c == b'-' && !yaml {
            return None;
        }
        self.s.trivia(p).map(|(_, e)| Scan::Skip(e))
    }

    fn comment(&mut self, p: usize, open: u8) -> Option<Scan> {
        if self.at(p) != open || self.at(p + 1) != b'*' {
            return None;
        }
        let k = usize::from(open != b'/');
        let body = p + 2;
        if body >= self.comment_fails[k] {
            return None;
        }
        let closer = if open == b'/' { "*/" } else { "*)" };
        match self.s.text[body..].find(closer) {
            Some(i) => Some(Scan::Skip(body + i + 2)),
            None => {
                self.comment_fails[k] = body;
                None
            }
        }
    }

    /// A `#name;` entity code, which v12's placeholder made text no rule takes.
    fn entity_code(&self, p: usize) -> bool {
        if self.at(p) != b'#' {
            return false;
        }
        let mut j = p + 1;
        while j < self.b.len() && (self.b[j].is_ascii_alphanumeric() || self.b[j] == b'_') {
            j += 1;
        }
        j > p + 1 && self.at(j) == b';'
    }

    fn scan(&mut self, n: Notation, p: usize) -> Option<Scan> {
        let c = self.b[p];
        match n {
            Notation::Ir => self.scan_ir(p, c),
            Notation::Ebnf => self.scan_ebnf(p, c),
            Notation::Abnf => self.scan_abnf(p, c),
            Notation::Peg => self.scan_peg(p, c),
        }
    }

    fn scan_ir(&mut self, p: usize, c: u8) -> Option<Scan> {
        if is_id_start(c) {
            if let Some(h) = self.header("railroad", p) {
                return Some(h);
            }
            for (word, kind) in IR_KEYWORDS {
                if !self.s.text[p..].starts_with(word) {
                    continue;
                }
                let id = self.id_end(p);
                return Some(if id > p + word.len() {
                    Scan::Tok(ID, id)
                } else {
                    Scan::Tok(kind, p + word.len())
                });
            }
        }
        let punct = match c {
            b'=' => Some(EQUALS),
            b';' => Some(SEMI),
            b'(' => Some(LPAREN),
            b',' => Some(COMMA),
            b')' => Some(RPAREN),
            _ => None,
        };
        if let Some(k) = punct {
            return Some(Scan::Tok(k, p + 1));
        }
        if is_id_start(c) {
            return Some(
                self.accessibility(p)
                    .unwrap_or(Scan::Tok(ID, self.id_end(p))),
            );
        }
        if c == b'"' || c == b'\'' {
            if let Some(s) = self.string(p) {
                return Some(s);
            }
        }
        if let Some(h) = self.hidden(p, c, true) {
            return Some(h);
        }
        self.comment(p, b'/')
    }

    fn scan_ebnf(&mut self, p: usize, c: u8) -> Option<Scan> {
        if is_id_start(c) {
            if let Some(h) = self.header("railroad-ebnf", p) {
                return Some(h);
            }
        }
        if c == b':' && self.s.text[p..].starts_with("::=") {
            return Some(Scan::Tok(DEFINE, p + 3));
        }
        if c == b'(' {
            return Some(self.comment(p, b'(').unwrap_or(Scan::Tok(LPAREN, p + 1)));
        }
        if c == b'?' {
            return Some(self.special(p).unwrap_or(Scan::Tok(QUESTION, p + 1)));
        }
        if c == b'-' {
            return Some(match self.s.trivia(p) {
                Some((_, e)) => Scan::Skip(e),
                None => Scan::Tok(MINUS, p + 1),
            });
        }
        let punct = match c {
            b'=' => Some(EQUALS),
            b';' => Some(SEMI),
            b'|' => Some(PIPE),
            b',' => Some(COMMA),
            b')' => Some(RPAREN),
            b'[' => Some(LBRACKET),
            b']' => Some(RBRACKET),
            b'{' => Some(LBRACE),
            b'}' => Some(RBRACE),
            b'*' => Some(STAR),
            b'+' => Some(PLUS),
            _ => None,
        };
        if let Some(k) = punct {
            return Some(Scan::Tok(k, p + 1));
        }
        if is_id_start(c) {
            return Some(
                self.accessibility(p)
                    .unwrap_or(Scan::Tok(ID, self.id_end(p))),
            );
        }
        if c == b'"' || c == b'\'' {
            if let Some(s) = self.string(p) {
                return Some(s);
            }
        }
        if let Some(h) = self.hidden(p, c, false) {
            return Some(h);
        }
        self.comment(p, b'/')
    }

    /// `\?(?=[^?;]*[^?\s;][^?;]*\?)[^?;]*\?`.
    fn special(&self, p: usize) -> Option<Scan> {
        let mut filled = false;
        for (j, ch) in self.s.text[p + 1..].char_indices() {
            if ch == ';' {
                return None;
            }
            if ch == '?' {
                return filled.then_some(Scan::Tok(SPECIAL, p + 1 + j + 1));
            }
            if !filled && !is_space(ch) {
                filled = true;
            }
        }
        None
    }

    fn scan_abnf(&mut self, p: usize, c: u8) -> Option<Scan> {
        if c.is_ascii_alphabetic() {
            if let Some(h) = self.header("railroad-abnf", p) {
                return Some(h);
            }
        }
        if c == b';' {
            let end = self.line_end(p + 1);
            return Some(if end > p + 1 {
                Scan::Skip(end)
            } else {
                Scan::Tok(SEMI, p + 1)
            });
        }
        let punct = match c {
            b'=' => Some(EQUALS),
            b'/' => Some(SLASH),
            b'(' => Some(LPAREN),
            b')' => Some(RPAREN),
            b'[' => Some(LBRACKET),
            b']' => Some(RBRACKET),
            _ => None,
        };
        if let Some(k) = punct {
            return Some(Scan::Tok(k, p + 1));
        }
        if c.is_ascii_alphabetic() {
            if let Some(a) = self.accessibility(p) {
                return Some(a);
            }
            let mut j = p + 1;
            while j < self.b.len() && (self.b[j].is_ascii_alphanumeric() || self.b[j] == b'-') {
                j += 1;
            }
            return Some(Scan::Tok(ID, j));
        }
        if c == b'"' {
            if let Some(i) = self.s.text[p + 1..].find('"') {
                return Some(Scan::Tok(STRING, p + 1 + i + 1));
            }
        }
        if c == b'%' {
            if let Some(e) = self.num_val(p) {
                return Some(Scan::Tok(NUM_VAL, e));
            }
        }
        if c.is_ascii_digit() || c == b'*' {
            let mut j = p;
            while self.at(j).is_ascii_digit() {
                j += 1;
            }
            if self.at(j) != b'*' {
                return Some(Scan::Tok(EXACT_REPEAT, j));
            }
            j += 1;
            while self.at(j).is_ascii_digit() {
                j += 1;
            }
            return Some(Scan::Tok(REPEAT, j));
        }
        self.hidden(p, c, true)
    }

    fn hex(&self, q: usize) -> usize {
        let mut j = q;
        while self.at(j).is_ascii_hexdigit() {
            j += 1;
        }
        j
    }

    /// `%[xXdDbB][0-9A-Fa-f]+(?:-[0-9A-Fa-f]+|\.[0-9A-Fa-f]+)*`.
    fn num_val(&self, p: usize) -> Option<usize> {
        if !matches!(self.at(p + 1) | 0x20, b'x' | b'd' | b'b') {
            return None;
        }
        let mut j = self.hex(p + 2);
        if j == p + 2 {
            return None;
        }
        loop {
            let c = self.at(j);
            if c != b'-' && c != b'.' {
                break;
            }
            let k = self.hex(j + 1);
            if k == j + 1 {
                break;
            }
            j = k;
        }
        Some(j)
    }

    fn scan_peg(&mut self, p: usize, c: u8) -> Option<Scan> {
        if is_id_start(c) {
            if let Some(h) = self.header("railroad-peg", p) {
                return Some(h);
            }
        }
        if c == b'<' && self.at(p + 1) == b'-' {
            return Some(Scan::Tok(ARROW, p + 2));
        }
        let punct = match c {
            b';' => Some(SEMI),
            b'/' => Some(SLASH),
            b'&' => Some(AMP),
            b'!' => Some(BANG),
            b'?' => Some(QUESTION),
            b'*' => Some(STAR),
            b'+' => Some(PLUS),
            b'(' => Some(LPAREN),
            b')' => Some(RPAREN),
            b'.' => Some(DOT),
            _ => None,
        };
        if let Some(k) = punct {
            return Some(Scan::Tok(k, p + 1));
        }
        if is_id_start(c) {
            return Some(
                self.accessibility(p)
                    .unwrap_or(Scan::Tok(ID, self.id_end(p))),
            );
        }
        if c == b'"' || c == b'\'' {
            if let Some(s) = self.string(p) {
                return Some(s);
            }
        }
        if let Some(h) = self.hidden(p, c, true) {
            return Some(h);
        }
        (c == b'#' && !self.entity_code(p)).then(|| Scan::Skip(self.line_end(p + 1)))
    }
}

fn lex(src: &str, from: usize, n: Notation) -> std::result::Result<Vec<Token>, usize> {
    let mut lx = Lexer {
        s: Scanner { text: src },
        b: src.as_bytes(),
        seen: false,
        comment_fails: [usize::MAX; 2],
    };
    let mut out = Vec::new();
    let mut p = from;
    while p < src.len() {
        match lx.scan(n, p) {
            Some(Scan::Tok(kind, e)) if e > p => {
                out.push(Token {
                    kind,
                    start: p,
                    end: e,
                });
                lx.seen = true;
                p = e;
            }
            Some(Scan::Skip(e)) if e > p => p = e,
            _ => return Err(p),
        }
    }
    out.push(Token {
        kind: EOF,
        start: src.len(),
        end: src.len(),
    });
    Ok(out)
}

// --- Values (convert.ts, display-text.ts) ----------------------------------------------------

/// `decodeEscapedString`: `\n`, `\r`, `\t` decoded, any other `\c` as `c`, a last `\` kept.
fn decode_escaped(image: &str) -> String {
    let body = inner(image);
    if !body.contains('\\') {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    let mut it = body.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' || it.peek().is_none() {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(e) => out.push(e),
            None => {}
        }
    }
    out
}

/// The text between the first and last character.
fn inner(image: &str) -> &str {
    let mut chars = image.chars();
    chars.next();
    chars.next_back();
    chars.as_str()
}

fn string_value(n: Notation, image: &str) -> String {
    if n == Notation::Abnf {
        inner(image).to_string()
    } else {
        decode_escaped(image)
    }
}

/// `titleValue`.
fn title_value(n: Notation, image: &str) -> String {
    let at = image.find("title").map_or(0, |i| i + 5);
    let value = one_line(&image[at..]);
    let quoted = matches!(value.chars().next(), Some(q @ ('"' | '\'')) if value.ends_with(q));
    if quoted {
        string_value(n, &value)
    } else {
        value
    }
}

/// U+FDD0: an `&` the author typed, held back while the codes are decoded.
const TYPED_AMP: char = '\u{fdd0}';

/// `displayText`: the token's text with each `#name;` code as its character, an `&name;` the
/// author typed as written.
fn display_text(raw: &str, convert: impl Fn(&str) -> String) -> String {
    if !raw.contains('#') {
        return convert(raw);
    }
    // `cook()`: each `#name;` / `#123;` code becomes `&name;` / `&#123;`.
    let mut cooked = String::with_capacity(raw.len());
    let b = raw.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        let c = b[i];
        if c == b'&' {
            cooked.push(TYPED_AMP);
            i += 1;
            continue;
        }
        if c == b'#' {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            if j > i + 1 && b.get(j) == Some(&b';') {
                let name = &raw[i + 1..j];
                cooked.push('&');
                if name.bytes().all(|d| d.is_ascii_digit()) {
                    cooked.push('#');
                }
                cooked.push_str(name);
                cooked.push(';');
                i = j + 1;
                continue;
            }
        }
        let ch = raw[i..].chars().next().unwrap_or('\0');
        cooked.push(ch);
        i += ch.len_utf8();
    }
    decode_entities(&convert(&cooked)).replace(TYPED_AMP, "&")
}

// --- Trees (tree.ts) -------------------------------------------------------------------------

struct Draft {
    kind: NodeKind,
    text: String,
    min: f64,
    children: Vec<Draft>,
    height: usize,
    literal: bool,
}

fn leaf(kind: NodeKind, text: String) -> Draft {
    Draft {
        kind,
        text,
        min: 0.0,
        children: Vec::new(),
        height: 1,
        literal: false,
    }
}

fn above(items: &[Draft]) -> usize {
    1 + items.iter().map(|d| d.height).max().unwrap_or(0)
}

fn list(kind: NodeKind, mut items: Vec<Draft>) -> Draft {
    if items.len() == 1 {
        return items.pop().expect("one item");
    }
    Draft {
        kind,
        text: String::new(),
        min: 0.0,
        height: above(&items),
        children: items,
        literal: false,
    }
}

fn wrap(kind: NodeKind, item: Draft, min: f64) -> Draft {
    Draft {
        kind,
        text: String::new(),
        min,
        height: item.height + 1,
        children: vec![item],
        literal: false,
    }
}

fn build(d: Draft, id: String) -> Node {
    let children = d
        .children
        .into_iter()
        .enumerate()
        .map(|(k, c)| build(c, format!("{id}/{k}")))
        .collect();
    Node {
        kind: d.kind,
        ast: id,
        text: d.text,
        min: d.min,
        literal: d.literal,
        children,
    }
}

// --- Parser (parser.ts and the notation parsers) ---------------------------------------------

/// A failed parse: an error diagnostic at a byte offset, or a limit.
enum Fail {
    At(usize),
    Limit(String),
}

type Res<T> = std::result::Result<T, Fail>;

/// `NESTING_GUARD`.
const NESTING_GUARD: usize = 500;

struct Parser<'a> {
    src: &'a str,
    n: Notation,
    t: Vec<Token>,
    i: usize,
    max_depth: usize,
    nest: usize,
}

impl<'a> Parser<'a> {
    fn kind(&self) -> u8 {
        self.kind_at(self.i)
    }

    fn kind_at(&self, j: usize) -> u8 {
        self.t.get(j).map_or(EOF, |t| t.kind)
    }

    fn raw(&self, j: usize) -> &'a str {
        let t = self.t[j];
        &self.src[t.start..t.end]
    }

    fn fail<T>(&self) -> Res<T> {
        Err(Fail::At(self.t[self.i.min(self.t.len() - 1)].start))
    }

    fn expect(&mut self, kind: u8) -> Res<usize> {
        if self.kind() != kind {
            return self.fail();
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn defines(&self, k: u8) -> bool {
        match self.n {
            Notation::Ir | Notation::Abnf => k == EQUALS,
            Notation::Ebnf => k == EQUALS || k == DEFINE,
            Notation::Peg => k == ARROW,
        }
    }

    fn starts_rule(&self) -> bool {
        self.kind() == ID && self.defines(self.kind_at(self.i + 1))
    }

    fn deep(&self, d: Draft) -> Res<Draft> {
        if d.height <= self.max_depth {
            Ok(d)
        } else {
            Err(Fail::Limit(format!(
                "Expressions are nested {} deep here, over the limit of {}.",
                d.height, self.max_depth
            )))
        }
    }

    fn nested<R>(&mut self, read: impl FnOnce(&mut Self) -> Res<R>) -> Res<R> {
        self.nest += 1;
        let guard = self.max_depth.max(NESTING_GUARD);
        let out = if self.nest > guard {
            Err(Fail::Limit(format!(
                "Groups are nested more than {guard} deep here, more than the parser reads."
            )))
        } else {
            read(self)
        };
        self.nest -= 1;
        out
    }

    fn start_element(&self) -> Res<()> {
        if self.starts_rule() || self.kind() == EOF {
            return self.fail();
        }
        Ok(())
    }

    fn written(&self, j: usize, convert: impl Fn(&str) -> String) -> String {
        display_text(self.raw(j), convert)
    }

    fn definition(&mut self) -> Res<Draft> {
        match self.n {
            Notation::Ir => self.ir_expression(),
            Notation::Ebnf => self.ebnf_choice(),
            Notation::Abnf => self.abnf_alternation(),
            Notation::Peg => self.peg_choice(),
        }
    }

    // IR.

    fn ir_expression(&mut self) -> Res<Draft> {
        self.start_element()?;
        let k = self.kind();
        if !(KW_NONTERMINAL..=KW_CHOICE).contains(&k) {
            return self.fail();
        }
        self.i += 1;
        self.expect(LPAREN)?;
        match k {
            KW_TERMINAL | KW_NONTERMINAL | KW_SPECIAL => {
                let s = self.expect(STRING)?;
                self.expect(RPAREN)?;
                let value = |c: &str| string_value(Notation::Ir, c);
                Ok(if k == KW_SPECIAL {
                    leaf(NodeKind::Special, value(self.raw(s)))
                } else {
                    let kind = if k == KW_TERMINAL {
                        NodeKind::Terminal
                    } else {
                        NodeKind::Nonterminal
                    };
                    leaf(kind, self.written(s, value))
                })
            }
            KW_OPTIONAL | KW_ONE_OR_MORE | KW_ZERO_OR_MORE => {
                let inner = self.nested(|p| p.ir_expression())?;
                self.expect(RPAREN)?;
                let d = match k {
                    KW_OPTIONAL => wrap(NodeKind::Optional, inner, 0.0),
                    KW_ONE_OR_MORE => wrap(NodeKind::Repetition, inner, 1.0),
                    _ => wrap(NodeKind::Repetition, inner, 0.0),
                };
                self.deep(d)
            }
            _ => {
                let items = self.nested(|p| {
                    let mut items = vec![p.ir_expression()?];
                    while p.kind() == COMMA {
                        p.i += 1;
                        items.push(p.ir_expression()?);
                    }
                    Ok(items)
                })?;
                self.expect(RPAREN)?;
                let kind = if k == KW_SEQUENCE {
                    NodeKind::Sequence
                } else {
                    NodeKind::Choice
                };
                self.deep(list(kind, items))
            }
        }
    }

    // EBNF, ABNF and PEG share `primaryAtom` (`notation.ts`).

    /// `primaryAtom`: a string, a name, or a group allowed by `groups`. `None` from `extra`
    /// means the token is not its atom.
    fn primary_atom(
        &mut self,
        groups: &[u8],
        read_group: fn(&mut Self) -> Res<Draft>,
        extra: fn(&mut Self, u8, usize) -> Option<Draft>,
    ) -> Res<Draft> {
        self.start_element()?;
        let k = self.kind();
        let j = self.i;
        if k == STRING {
            self.i += 1;
            let n = self.n;
            return Ok(leaf(
                NodeKind::Terminal,
                self.written(j, |s| string_value(n, s)),
            ));
        }
        if k == ID {
            self.i += 1;
            return Ok(leaf(NodeKind::Nonterminal, self.written(j, str::to_string)));
        }
        if let Some(d) = extra(self, k, j) {
            return Ok(d);
        }
        let closer = match k {
            LPAREN => RPAREN,
            LBRACKET => RBRACKET,
            LBRACE => RBRACE,
            _ => return self.fail(),
        };
        if !groups.contains(&k) {
            return self.fail();
        }
        self.i += 1;
        let inner = self.nested(read_group)?;
        self.expect(closer)?;
        match k {
            LPAREN => Ok(inner),
            LBRACKET => self.deep(wrap(NodeKind::Optional, inner, 0.0)),
            _ => self.deep(wrap(NodeKind::Repetition, inner, 0.0)),
        }
    }

    /// `quantified`: `?`, `+` or `*` around `inner`.
    fn quantified(&self, inner: Draft, op: u8) -> Res<Draft> {
        self.deep(match op {
            QUESTION => wrap(NodeKind::Optional, inner, 0.0),
            PLUS => wrap(NodeKind::Repetition, inner, 1.0),
            _ => wrap(NodeKind::Repetition, inner, 0.0),
        })
    }

    // EBNF.

    fn ebnf_choice(&mut self) -> Res<Draft> {
        let mut items = vec![self.ebnf_sequence()?];
        while self.kind() == PIPE {
            self.i += 1;
            items.push(self.ebnf_sequence()?);
        }
        self.deep(list(NodeKind::Choice, items))
    }

    fn ebnf_sequence(&mut self) -> Res<Draft> {
        let mut items = vec![self.ebnf_term()?];
        loop {
            let k = self.kind();
            if k == COMMA {
                self.i += 1;
                items.push(self.ebnf_term()?);
            } else if matches!(k, STRING | ID | SPECIAL | LPAREN | LBRACKET | LBRACE)
                && !self.starts_rule()
            {
                items.push(self.ebnf_term()?);
            } else {
                break;
            }
        }
        self.deep(list(NodeKind::Sequence, items))
    }

    fn ebnf_term(&mut self) -> Res<Draft> {
        let mut d = self.ebnf_primary()?;
        loop {
            let k = self.kind();
            if !matches!(k, QUESTION | STAR | PLUS | MINUS) {
                return Ok(d);
            }
            self.i += 1;
            if k == MINUS {
                let except = self.ebnf_primary()?;
                d = self.deep(list(
                    NodeKind::Sequence,
                    vec![d, leaf(NodeKind::Terminal, "-".into()), except],
                ))?;
            } else {
                d = self.quantified(d, k)?;
            }
        }
    }

    fn ebnf_primary(&mut self) -> Res<Draft> {
        self.primary_atom(
            &[LPAREN, LBRACKET, LBRACE],
            |p| p.ebnf_choice(),
            |p, k, j| {
                (k == SPECIAL).then(|| {
                    p.i += 1;
                    leaf(
                        NodeKind::Special,
                        crate::v13::core::svg::style::js_trim(inner(p.raw(j))).to_string(),
                    )
                })
            },
        )
    }

    // ABNF.

    fn abnf_alternation(&mut self) -> Res<Draft> {
        let mut items = vec![self.abnf_concatenation()?];
        while self.kind() == SLASH {
            self.i += 1;
            items.push(self.abnf_concatenation()?);
        }
        self.deep(list(NodeKind::Choice, items))
    }

    fn abnf_concatenation(&mut self) -> Res<Draft> {
        let mut items = vec![self.abnf_element()?];
        while matches!(
            self.kind(),
            REPEAT | EXACT_REPEAT | STRING | NUM_VAL | ID | LPAREN | LBRACKET
        ) && !self.starts_rule()
        {
            items.push(self.abnf_element()?);
        }
        self.deep(list(NodeKind::Sequence, items))
    }

    fn abnf_element(&mut self) -> Res<Draft> {
        self.start_element()?;
        if !matches!(self.kind(), REPEAT | EXACT_REPEAT) {
            return self.abnf_primary();
        }
        let r = self.i;
        self.i += 1;
        let inner = self.abnf_primary()?;
        let (min, max) = repeat_bounds(self.raw(r));
        if min == 0.0 && max == 1.0 {
            return self.deep(wrap(NodeKind::Optional, inner, 0.0));
        }
        self.deep(wrap(NodeKind::Repetition, inner, min))
    }

    fn abnf_primary(&mut self) -> Res<Draft> {
        self.primary_atom(
            &[LPAREN, LBRACKET],
            |p| p.abnf_alternation(),
            |p, k, j| {
                (k == NUM_VAL).then(|| {
                    p.i += 1;
                    leaf(NodeKind::Terminal, p.written(j, str::to_string))
                })
            },
        )
    }

    // PEG.

    fn peg_choice(&mut self) -> Res<Draft> {
        let mut items = vec![self.peg_sequence()?];
        while self.kind() == SLASH {
            self.i += 1;
            items.push(self.peg_sequence()?);
        }
        self.deep(list(NodeKind::Choice, items))
    }

    fn peg_sequence(&mut self) -> Res<Draft> {
        let mut items = vec![self.peg_prefix()?];
        while matches!(self.kind(), AMP | BANG | STRING | ID | LPAREN | DOT) && !self.starts_rule()
        {
            items.push(self.peg_prefix()?);
        }
        self.deep(list(NodeKind::Sequence, items))
    }

    fn peg_prefix(&mut self) -> Res<Draft> {
        self.start_element()?;
        let k = self.kind();
        if k != AMP && k != BANG {
            return self.peg_suffix();
        }
        self.i += 1;
        let inner = self.peg_suffix()?;
        let label = match inner.kind {
            NodeKind::Terminal => format!("\"{}\"", inner.text),
            NodeKind::Nonterminal | NodeKind::Special => inner.text,
            _ => "(...)".to_string(),
        };
        let mut d = leaf(
            NodeKind::Special,
            format!("{}{label}", if k == AMP { '&' } else { '!' }),
        );
        d.literal = true;
        Ok(d)
    }

    fn peg_suffix(&mut self) -> Res<Draft> {
        let inner = self.peg_primary()?;
        let k = self.kind();
        if !matches!(k, QUESTION | STAR | PLUS) {
            return Ok(inner);
        }
        self.i += 1;
        self.quantified(inner, k)
    }

    fn peg_primary(&mut self) -> Res<Draft> {
        self.primary_atom(
            &[LPAREN],
            |p| p.peg_choice(),
            |p, k, _| {
                (k == DOT).then(|| {
                    p.i += 1;
                    let mut d = leaf(NodeKind::Special, ".".into());
                    d.literal = true;
                    d
                })
            },
        )
    }
}

/// `repeatBounds`: `n*m` (an empty `n` is 0, an empty `m` unbounded), or exactly `n`.
fn repeat_bounds(text: &str) -> (f64, f64) {
    let int = |s: &str| s.parse::<f64>().unwrap_or(f64::NAN);
    match text.find('*') {
        None => (int(text), int(text)),
        Some(star) => {
            let (lo, hi) = (&text[..star], &text[star + 1..]);
            (
                if lo.is_empty() { 0.0 } else { int(lo) },
                if hi.is_empty() {
                    f64::INFINITY
                } else {
                    int(hi)
                },
            )
        }
    }
}

/// `parseRailroad`.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<RailroadModel> {
    let n = notation_of(src, pre).unwrap_or(Notation::Ir);
    let tokens =
        lex(src, pre.body_start, n).map_err(|at| syntax_error(src, at, "Unexpected character"))?;
    let mut p = Parser {
        src,
        n,
        t: tokens,
        i: 0,
        max_depth: limits.max_depth,
        nest: 0,
    };
    let fail = |f: Fail| match f {
        Fail::At(at) => syntax_error(src, at, "Unexpected token in a railroad diagram"),
        Fail::Limit(m) => limit_error(m),
    };
    if p.kind() != HEADER {
        return Err(fail(Fail::At(p.t[0].start)));
    }
    p.i += 1;
    let (mut acc_title, mut acc_descr) = (String::new(), String::new());
    loop {
        match p.kind() {
            K_TITLE => {
                let _ = title_value(n, p.raw(p.i));
            }
            K_ACC_TITLE => acc_title = acc_title_value(p.raw(p.i)),
            K_ACC_DESCR => acc_descr = acc_descr_value(p.raw(p.i)),
            _ => break,
        }
        p.i += 1;
    }
    let mut rules = Vec::new();
    let mut named: HashMap<String, usize> = HashMap::new();
    while p.kind() != EOF {
        if p.kind() != ID {
            return Err(fail(Fail::At(p.t[p.i].start)));
        }
        let j = p.i;
        p.i += 1;
        let name = p.written(j, str::to_string);
        if !p.defines(p.kind()) {
            return Err(fail(Fail::At(p.t[p.i].start)));
        }
        p.i += 1;
        let draft = p.definition().map_err(fail)?;
        p.expect(SEMI).map_err(fail)?;
        let count = named.entry(name.clone()).or_insert(0);
        *count += 1;
        let ast = if *count == 1 {
            format!("rule:{name}")
        } else {
            format!("rule:{name}@{count}")
        };
        let definition = build(draft, format!("{ast}/0"));
        rules.push(Rule {
            name,
            ast,
            definition,
        });
    }
    Ok(RailroadModel {
        notation: n,
        rules,
        acc_title,
        acc_descr,
    })
}
