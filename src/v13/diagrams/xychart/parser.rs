//! The XY chart lexer, parser and model builder. Ports `src/parser/{v12-text,lexer,parser,
//! build}.ts` of `@mermaid-js/diagram-xychart`: v12's `xychart.jison` lexer rules (first match
//! wins per start condition, ASCII case folding) over the text v12's lexer saw, then the grammar
//! rule for rule, then v12's DB setters in statement order. Every error diagnostic is a rejected
//! source; warnings are not reported.
//!
//! Known gap: the source view's tag-quote conversion and dropped `;` are not applied; comments,
//! directives (as v12's regex reads them), CR, the leading blanks and entities are.

use super::{Datum, Plot, XAxis, XData, XyChartModel, YAxis};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{is_space, Preprocessed};
use crate::v13::core::svg::escape::js_number;
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::diagrams::chart_kit::{
    decode_placeholders, js_number_of, v12_holes_with, v12_text,
};
use crate::Result;

/// The token kinds (`tokens.ts`), with the lexer's trivia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum T {
    XyChart,
    ChartOrientation,
    Title,
    XAxis,
    YAxis,
    Line,
    Bar,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultiline,
    AccDescrMultilineValue,
    AccDescrMultilineEnd,
    SquareBracesStart,
    SquareBracesEnd,
    ArrowDelimiter,
    NumberWithDecimal,
    DeadMdRule,
    StringStart,
    Str,
    StringEnd,
    Alpha,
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
    Blanks,
    Semi,
    Eof,
    Newline,
    Comment,
    Error,
    /// The end of the token stream.
    End,
}

/// Start conditions of `xychart.jison`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum S {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    String,
    AxisData,
    AxisBandData,
    Data,
    DataInner,
}

/// `v12Directives`: the spans v12's directive regex removed from the body `src[from…]`.
fn v12_directives(src: &str, from: usize) -> Vec<(usize, usize)> {
    let b = src.as_bytes();
    let is_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let spaces = |mut i: usize| {
        while i < src.len() {
            let c = src[i..].chars().next().unwrap_or(' ');
            if !is_space(c) {
                break;
            }
            i += c.len_utf8();
        }
        i
    };
    let words = |mut i: usize| {
        while i < b.len() && is_word(b[i]) {
            i += 1;
        }
        i
    };
    let closes = |i: usize| b.get(i) == Some(&b'}') && src[i + 1..].starts_with("%%");
    let mut out = Vec::new();
    let mut next = src[from..].find("%%{").map(|i| i + from);
    while let Some(at) = next {
        let name_start = spaces(at + 3);
        let name_end = words(name_start);
        if name_end == name_start {
            next = src[at + 1..].find("%%{").map(|i| i + at + 1);
            continue;
        }
        let colon = spaces(name_end);
        let mut i = spaces(if b.get(colon) == Some(&b':') {
            colon + 1
        } else {
            name_end
        });
        let word = words(i);
        if word > i {
            i = word;
        } else {
            while i < src.len() {
                let c = src[i..].chars().next().unwrap_or(' ');
                if c == '\u{2028}' || c == '\u{2029}' || closes(i) {
                    break;
                }
                i += c.len_utf8();
            }
        }
        i = spaces(i);
        if closes(i) {
            i += 3;
        }
        out.push((at, i));
        next = src[i..].find("%%{").map(|j| j + i);
    }
    out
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

/// The source text of `xychart.jison`'s three dead `md_string` rules, lower case.
fn dead_md_rule() -> String {
    format!(
        "`){}{{ this.pushstate(md_string); }}\n<md_string>(?:(?!`\").)+{}{{ return md_str; }}\n<md_string>(?:`",
        " ".repeat(36),
        " ".repeat(18)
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

    /// `\r?\n`.
    fn line_break(&self, p: usize) -> Option<usize> {
        let q = if self.is(p, '\r') { p + 1 } else { p };
        self.is(q, '\n').then_some(q + 1)
    }

    fn digits(&self, p: usize) -> usize {
        self.while_from(p, |c| c.is_ascii_digit())
    }

    /// `[+-]?(?:\d+(?:\.\d+)?|\.\d+)`.
    fn number(&self, p: usize) -> Option<usize> {
        let s = if matches!(self.at(p), Some('+' | '-')) {
            p + 1
        } else {
            p
        };
        let int = self.digits(s);
        if int > s {
            if !self.is(int, '.') {
                return Some(int);
            }
            let frac = self.digits(int + 1);
            return Some(if frac > int + 1 { frac } else { int });
        }
        if !self.is(s, '.') {
            return None;
        }
        let frac = self.digits(s + 1);
        (frac > s + 1).then_some(frac)
    }

    fn exact(&self, word: &str, p: usize) -> Option<usize> {
        self.literal(word, p)
    }
}

/// What a rule does to the start-condition stack.
#[derive(Clone, Copy)]
enum A {
    None,
    Begin(S),
    Pop,
}

/// Rule `k` at `p`: its end, kind and action.
fn rule(x: &Scan<'_>, dead: &str, k: usize, p: usize) -> Option<(usize, T, A)> {
    use A::{Begin, None as No, Pop};
    Some(match k {
        0 => (x.comment(p)?, T::Comment, No),
        1 => (x.comment_after(p)?, T::Comment, No),
        2 | 3 => (x.line_break(p)?, T::Newline, Pop),
        4 => (x.run(p, |c| c == '\n' || c == '\r')?, T::Newline, No),
        5 => (x.any_comment(p)?, T::Comment, No),
        6 => (x.keyword("title", p)?, T::Title, No),
        7 => (
            x.word_then("acctitle", ':', p)?,
            T::AccTitle,
            Begin(S::AccTitle),
        ),
        8 => (x.line_end(p), T::AccTitleValue, Pop),
        9 => (
            x.word_then("accdescr", ':', p)?,
            T::AccDescr,
            Begin(S::AccDescr),
        ),
        10 => (x.line_end(p), T::AccDescrValue, Pop),
        11 => (
            x.word_then("accdescr", '{', p)?,
            T::AccDescrMultiline,
            Begin(S::AccDescrMultiline),
        ),
        12 => (x.char1(p, '}')?, T::AccDescrMultilineEnd, Pop),
        13 => (x.until('}', p), T::AccDescrMultilineValue, No),
        14 => (x.keyword("xychart-beta", p)?, T::XyChart, No),
        15 => (x.keyword("xychart", p)?, T::XyChart, No),
        16 => (
            x.literal("vertical", p)
                .or_else(|| x.literal("horizontal", p))?,
            T::ChartOrientation,
            No,
        ),
        17 => (x.keyword("x-axis", p)?, T::XAxis, Begin(S::AxisData)),
        18 => (x.keyword("y-axis", p)?, T::YAxis, Begin(S::AxisData)),
        19 => (
            x.char1(p, '[')?,
            T::SquareBracesStart,
            Begin(S::AxisBandData),
        ),
        20 => (
            (x.is(p, '-') && x.is(p + 1, '-') && x.is(p + 2, '>')).then_some(p + 3)?,
            T::ArrowDelimiter,
            No,
        ),
        21 => (x.keyword("line", p)?, T::Line, Begin(S::Data)),
        22 => (x.keyword("bar", p)?, T::Bar, Begin(S::Data)),
        23 => (x.char1(p, '[')?, T::SquareBracesStart, Begin(S::DataInner)),
        24 => (x.number(p)?, T::NumberWithDecimal, No),
        25 => (x.char1(p, ']')?, T::SquareBracesEnd, Pop),
        26 => (x.exact(dead, p)?, T::DeadMdRule, Pop),
        27 => (x.char1(p, '"')?, T::StringStart, Begin(S::String)),
        28 => (x.char1(p, '"')?, T::StringEnd, Pop),
        29 => (x.until('"', p), T::Str, No),
        30 => (x.char1(p, '[')?, T::SquareBracesStart, No),
        31 => (x.char1(p, ']')?, T::SquareBracesEnd, No),
        32 => (x.run(p, |c| c.is_ascii_alphabetic())?, T::Alpha, No),
        33 => (x.char1(p, ':')?, T::Colon, No),
        34 => (x.char1(p, '+')?, T::Plus, No),
        35 => (x.char1(p, ',')?, T::Comma, No),
        36 => (x.char1(p, '=')?, T::Equals, No),
        37 => (x.char1(p, '*')?, T::Mult, No),
        38 => (x.char1(p, '#')?, T::Brkt, No),
        39 => (x.char1(p, '_')?, T::Underscore, No),
        40 => (x.char1(p, '.')?, T::Dot, No),
        41 => (x.char1(p, '&')?, T::Amp, No),
        42 => (x.char1(p, '-')?, T::Minus, No),
        43 => (x.run(p, |c| c.is_ascii_digit())?, T::Num, No),
        44 => (x.run(p, is_js_space)?, T::Blanks, No),
        45 => (x.char1(p, ';')?, T::Semi, No),
        46 => ((p == x.n()).then_some(p)?, T::Eof, No),
        _ => return None,
    })
}

const INITIAL_RULES: &[usize] = &[
    0, 1, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 26, 27, 30, 31, 32, 33, 34, 35, 36, 37,
    38, 39, 40, 41, 42, 43, 44, 45, 46,
];
const AXIS_DATA_RULES: &[usize] = &[
    0, 1, 2, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 19, 20, 21, 22, 24, 26, 27, 30, 31, 32, 33, 34,
    35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
];
const AXIS_BAND_DATA_RULES: &[usize] = &[
    0, 1, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 25, 26, 27, 30, 31, 32, 33, 34, 35, 36,
    37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
];
const DATA_RULES: &[usize] = &[
    0, 1, 3, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 23, 26, 27, 30, 31, 32, 33, 34, 35, 36,
    37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
];
const DATA_INNER_RULES: &[usize] = &[
    0, 1, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 24, 25, 26, 27, 30, 31, 32, 33, 34, 35,
    36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
];

fn rules_of(s: S) -> &'static [usize] {
    match s {
        S::Initial => INITIAL_RULES,
        S::AccTitle => &[8],
        S::AccDescr => &[10],
        S::AccDescrMultiline => &[12, 13],
        S::String => &[28, 29],
        S::AxisData => AXIS_DATA_RULES,
        S::AxisBandData => AXIS_BAND_DATA_RULES,
        S::Data => DATA_RULES,
        S::DataInner => DATA_INNER_RULES,
    }
}

/// `lexTable`: every step, to the one at the end of the text.
fn lex(text: &[char]) -> Vec<Tok> {
    let x = Scan { t: text };
    let dead = dead_md_rule();
    let n = x.n();
    let mut out = Vec::with_capacity(n / 3 + 8);
    let mut state = S::Initial;
    let mut stack: Vec<S> = Vec::new();
    let mut p = 0;
    let mut stalled = 0;
    loop {
        let done = p >= n;
        let matched = rules_of(state).iter().find_map(|&k| rule(&x, &dead, k, p));
        match matched {
            Some((e, kind, action)) => {
                match action {
                    A::None => {}
                    A::Begin(s) => {
                        stack.push(state);
                        state = s;
                    }
                    A::Pop => state = stack.pop().unwrap_or(S::Initial),
                }
                out.push(Tok { kind, s: p, e });
                let mut e = e;
                // A zero-width match changes the state; guard against one that would not.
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
            | T::AccDescrMultiline
            | T::AccDescrMultilineEnd
            | T::DeadMdRule
            | T::Blanks
    )
}

/// jison's `alphaNumToken`.
fn alpha_num(k: T) -> bool {
    matches!(
        k,
        T::Amp
            | T::Num
            | T::Alpha
            | T::Plus
            | T::Equals
            | T::Mult
            | T::Dot
            | T::Brkt
            | T::Minus
            | T::Underscore
    )
}

fn text_start(k: T) -> bool {
    alpha_num(k) || k == T::Str
}

fn eol(k: T) -> bool {
    matches!(k, T::Newline | T::Semi | T::Eof)
}

fn statement_start(k: T) -> bool {
    matches!(
        k,
        T::Title
            | T::XAxis
            | T::YAxis
            | T::Line
            | T::Bar
            | T::AccTitle
            | T::AccDescr
            | T::AccDescrMultilineValue
    )
}

fn after_statement(k: T) -> bool {
    eol(k) || statement_start(k) || k == T::End
}

/// A text node: its value and whether it was quoted.
struct Text {
    text: String,
}

/// One statement, in source order.
enum Node {
    Header(Option<String>),
    Title(String),
    AccTitle(String),
    AccDescr(String),
    Axis {
        x: bool,
        title: Option<Text>,
        categories: Option<Vec<Text>>,
        range: Option<(String, String)>,
    },
    Plot {
        bar: bool,
        name: Option<Text>,
        points: Vec<(String, Option<String>)>,
    },
}

/// A failed rule: the source offset of the token it stopped at.
type Step<X> = std::result::Result<X, (usize, String)>;

struct Parser<'a> {
    toks: &'a [Tok],
    text: &'a [char],
    at: &'a [usize],
    i: usize,
    last: usize,
    points: usize,
    max_points: usize,
}

impl Parser<'_> {
    fn kind(&self) -> T {
        self.toks[self.i].kind
    }

    fn is(&self, f: impl Fn(T) -> bool) -> bool {
        f(self.kind())
    }

    /// Move to the next token that is not trivia.
    fn skip(&mut self) {
        while self.i + 1 < self.toks.len() && skipped(self.toks[self.i].kind) {
            self.i += 1;
        }
    }

    fn take(&mut self) -> String {
        let t = self.toks[self.i];
        let s: String = self.text[t.s..t.e].iter().collect();
        self.last = self.i;
        if self.i + 1 < self.toks.len() {
            self.i += 1;
        }
        self.skip();
        decode_placeholders(&s)
    }

    fn fail<X>(&self, what: &str) -> Step<X> {
        let t = self.toks[self.i];
        let src_at = self.at.get(t.s).copied().unwrap_or(usize::MAX);
        let found: String = self.text[t.s..t.e].iter().collect();
        Err((src_at, format!("Expected {what}, got `{}`", found.trim())))
    }

    fn expect(&mut self, f: impl Fn(T) -> bool, what: &str) -> Step<String> {
        if !self.is(f) {
            return self.fail(what);
        }
        Ok(self.take())
    }

    /// The kind of the next token after `i` that is not a comment.
    fn kind_after(&self, i: usize) -> T {
        let mut j = i + 1;
        while j + 1 < self.toks.len() && self.toks[j].kind == T::Comment {
            j += 1;
        }
        self.toks.get(j).map_or(T::End, |t| t.kind)
    }

    /// A string at the cursor must be closed.
    fn closed(&self) -> Step<()> {
        if self.kind_after(self.i) == T::StringEnd {
            return Ok(());
        }
        let t = self.toks[self.i];
        let src_at = self.at.get(t.s).copied().unwrap_or(usize::MAX);
        Err((src_at, "Unclosed string".to_string()))
    }

    fn end(&self) -> Step<()> {
        if self.is(after_statement) {
            Ok(())
        } else {
            self.fail("a line break or `;`")
        }
    }

    /// Whether blanks lie between the last token consumed and the current one.
    fn blanks_before(&self) -> bool {
        (self.last + 1..self.i).any(|j| self.toks[j].kind == T::Blanks)
    }

    fn header(&mut self, nodes: &mut Vec<Node>) -> Step<()> {
        loop {
            if self.is(eol) {
                self.take();
            } else if self.kind() == T::XyChart {
                self.take();
                let mut orientation = None;
                if self.kind() == T::ChartOrientation {
                    orientation = Some(self.take());
                } else if !self.is(after_statement) && self.kind() != T::XyChart {
                    return self.fail("`vertical` or `horizontal`");
                }
                nodes.push(Node::Header(orientation));
            } else {
                return Ok(());
            }
        }
    }

    fn document(&mut self, nodes: &mut Vec<Node>) -> Step<()> {
        loop {
            let k = self.kind();
            if k == T::End {
                return Ok(());
            }
            if eol(k) {
                self.take();
                continue;
            }
            let node = self.statement()?;
            nodes.push(node);
        }
    }

    fn statement(&mut self) -> Step<Node> {
        match self.kind() {
            T::Title => {
                self.take();
                let text = self.text_node("a title")?;
                self.end()?;
                Ok(Node::Title(js_trim(&text.text).to_string()))
            }
            k @ (T::XAxis | T::YAxis) => self.axis(k == T::XAxis),
            k @ (T::Line | T::Bar) => self.plot(k == T::Bar),
            k @ (T::AccTitle | T::AccDescr) => {
                self.take();
                let text = js_trim(&self.take()).to_string();
                self.end()?;
                Ok(if k == T::AccTitle {
                    Node::AccTitle(text)
                } else {
                    Node::AccDescr(text)
                })
            }
            T::AccDescrMultilineValue => {
                let text = js_trim(&self.take()).to_string();
                self.end()?;
                Ok(Node::AccDescr(text))
            }
            _ => self.fail("a statement"),
        }
    }

    fn axis(&mut self, x: bool) -> Step<Node> {
        self.take();
        let mut title = None;
        let mut categories = None;
        let mut range = None;
        if self.is(text_start) {
            title = Some(self.text_node("an axis title")?);
        }
        if x && self.kind() == T::SquareBracesStart {
            self.take();
            let mut list = vec![self.text_node("a category")?];
            while self.kind() == T::Comma {
                self.take();
                list.push(self.text_node("a category")?);
            }
            self.expect(|k| k == T::SquareBracesEnd, "`]`")?;
            categories = Some(list);
        } else if self.kind() == T::NumberWithDecimal {
            let min = self.take();
            self.expect(|k| k == T::ArrowDelimiter, "`-->`")?;
            let max = self.expect(|k| k == T::NumberWithDecimal, "a number")?;
            range = Some((min, max));
        } else if title.is_none() {
            return self.fail("an axis title, categories or a range");
        }
        self.end()?;
        Ok(Node::Axis {
            x,
            title,
            categories,
            range,
        })
    }

    fn plot(&mut self, bar: bool) -> Step<Node> {
        self.take();
        let mut name = None;
        if self.is(text_start) {
            name = Some(self.text_node("a plot name")?);
        }
        self.expect(|k| k == T::SquareBracesStart, "`[`")?;
        let mut points = vec![self.point()?];
        while self.kind() == T::Comma {
            self.take();
            points.push(self.point()?);
        }
        self.expect(|k| k == T::SquareBracesEnd, "`]`")?;
        self.end()?;
        Ok(Node::Plot { bar, name, points })
    }

    fn point(&mut self) -> Step<(String, Option<String>)> {
        let value = self.expect(|k| k == T::NumberWithDecimal, "a number")?;
        let mut label = None;
        if self.kind() == T::Str {
            self.closed()?;
            label = Some(self.take());
        }
        self.points += 1;
        if self.points > self.max_points {
            return Err((usize::MAX, String::new()));
        }
        Ok((value, label))
    }

    /// jison's `text`: a string, or a run of `alphaNumToken`s joined by one space where blanks
    /// lie between them.
    fn text_node(&mut self, what: &str) -> Step<Text> {
        if !self.is(text_start) {
            return self.fail(what);
        }
        if self.kind() == T::Str {
            self.closed()?;
            return Ok(Text { text: self.take() });
        }
        let mut text = self.take();
        while self.is(alpha_num) {
            if self.blanks_before() {
                text.push(' ');
            }
            text.push_str(&self.take());
        }
        Ok(Text { text })
    }
}

/// `XyChartBuilder`: v12's DB setters.
struct Builder {
    x_title: String,
    x: XData,
    y_title: String,
    y_min: f64,
    y_max: f64,
    has_x: bool,
    has_y: bool,
    plots: Vec<Plot>,
}

impl Builder {
    fn set_x_range(&mut self, min: f64, max: f64) {
        self.x = XData::Linear(min, max);
        self.has_x = true;
    }

    fn add_plot(&mut self, bar: bool, name: &str, points: &[(f64, String)]) {
        let values: Vec<f64> = points.iter().map(|p| p.0).collect();
        let index = self.plots.len();
        let data = self.transform(&values);
        let point_labels = if bar {
            None
        } else {
            let labels: Vec<String> = points.iter().map(|p| js_trim(&p.1).to_string()).collect();
            labels.iter().any(|l| !l.is_empty()).then_some(labels)
        };
        self.plots.push(Plot {
            ast: format!("plot:{}", index + 1),
            bar,
            name: js_trim(name).to_string(),
            index,
            data,
            point_labels,
        });
    }

    /// v12's `transformDataWithoutCategory`.
    fn transform(&mut self, values: &[f64]) -> Vec<Datum> {
        if values.is_empty() {
            return Vec::new();
        }
        if !self.has_x {
            let (pmin, pmax) = match self.x {
                XData::Linear(a, b) => (a, b),
                XData::Band(_) => (f64::INFINITY, f64::NEG_INFINITY),
            };
            self.set_x_range(js_min(pmin, 1.0), js_max(pmax, values.len() as f64));
        }
        let data = match &self.x {
            XData::Band(c) if values.len() > c.len() => &values[..c.len()],
            _ => values,
        };
        if !self.has_y {
            for &v in data {
                self.y_min = js_min(self.y_min, v);
                self.y_max = js_max(self.y_max, v);
            }
        }
        match &self.x {
            XData::Band(c) => c
                .iter()
                .enumerate()
                .map(|(i, c)| Datum {
                    x: c.clone(),
                    y: data.get(i).copied(),
                })
                .collect(),
            &XData::Linear(min, max) => {
                if data.len() == 1 {
                    return vec![Datum {
                        x: js_number(min),
                        y: Some(data[0]),
                    }];
                }
                let step = (max - min) / (data.len() - 1) as f64;
                data.iter()
                    .enumerate()
                    .map(|(i, &y)| Datum {
                        x: js_number(min + i as f64 * step),
                        y: Some(y),
                    })
                    .collect()
            }
        }
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    crate::v13::diagrams::chart_kit::js_min(a, b)
}

fn js_max(a: f64, b: f64) -> f64 {
    crate::v13::diagrams::chart_kit::js_max(a, b)
}

/// `RE_MARKDOWN_STRING`: backticks at both ends, none within.
fn is_markdown_string(t: &str) -> bool {
    t.len() >= 2 && t.starts_with('`') && t.ends_with('`') && !t[1..t.len() - 1].contains('`')
}

/// `parseXyChart`: the model, or the first error.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<XyChartModel> {
    let from = pre.body_start.min(src.len());
    let holes = v12_holes_with(src, from, v12_directives(src, from));
    let (text, at) = v12_text(src, from, &holes);
    let toks = lex(&text);
    let mut p = Parser {
        toks: &toks,
        text: &text,
        at: &at,
        i: 0,
        last: 0,
        points: 0,
        max_points: limits.max_nodes,
    };
    p.skip();
    let mut nodes = Vec::new();
    let parsed = p.header(&mut nodes).and_then(|()| p.document(&mut nodes));
    if let Err((offset, message)) = parsed {
        if offset == usize::MAX && message.is_empty() {
            return Err(limit_error(format!(
                "The chart has more than {} data points (maxNodes)",
                limits.max_nodes
            )));
        }
        return Err(syntax_error(src, offset.min(src.len()), message));
    }
    let model = build(&nodes, pre);
    if model.plots.is_empty() {
        return Err(syntax_error(
            src,
            src.len(),
            "No Plot to render, please provide a plot with some data",
        ));
    }
    Ok(model)
}

/// `buildModel`.
fn build(nodes: &[Node], pre: &Preprocessed) -> XyChartModel {
    let mut b = Builder {
        x_title: String::new(),
        x: XData::Band(Vec::new()),
        y_title: String::new(),
        y_min: f64::INFINITY,
        y_max: f64::NEG_INFINITY,
        has_x: false,
        has_y: false,
        plots: Vec::new(),
    };
    let mut horizontal = None;
    let mut title: Option<(String, String)> = None;
    let mut acc_title = String::new();
    let mut acc_descr = String::new();
    let (mut x_ast, mut y_ast) = (None, None);
    let (mut titles, mut xs, mut ys) = (0, 0, 0);
    let ast = |stem: &str, n: usize| {
        if n == 1 {
            stem.to_string()
        } else {
            format!("{stem}@{n}")
        }
    };
    for n in nodes {
        match n {
            Node::Header(o) => {
                if let Some(o) = o {
                    horizontal = Some(o == "horizontal");
                }
            }
            Node::Title(t) => {
                titles += 1;
                title = Some((t.clone(), ast("title", titles)));
            }
            Node::AccTitle(t) => acc_title = t.clone(),
            Node::AccDescr(t) => acc_descr = collapse_indents(t),
            Node::Axis {
                x,
                title,
                categories,
                range,
            } => {
                let t = title.as_ref().map_or("", |t| t.text.as_str());
                if *x {
                    xs += 1;
                    x_ast = Some(ast("x-axis", xs));
                    if let Some(c) = categories {
                        b.x = XData::Band(c.iter().map(|c| js_trim(&c.text).to_string()).collect());
                        b.has_x = true;
                    } else if let Some((min, max)) = range {
                        b.set_x_range(js_number_of(min), js_number_of(max));
                    }
                    b.x_title = js_trim(t).to_string();
                } else {
                    ys += 1;
                    y_ast = Some(ast("y-axis", ys));
                    if let Some((min, max)) = range {
                        b.y_min = js_number_of(min);
                        b.y_max = js_number_of(max);
                        b.has_y = true;
                    }
                    b.y_title = js_trim(t).to_string();
                }
            }
            Node::Plot { bar, name, points } => {
                let points: Vec<(f64, String)> = points
                    .iter()
                    .map(|(v, l)| (js_number_of(v), l.clone().unwrap_or_default()))
                    .collect();
                b.add_plot(*bar, name.as_ref().map_or("", |t| t.text.as_str()), &points);
            }
        }
    }
    let empty = b.y_min > b.y_max && !b.has_y;
    let y_axis = YAxis {
        title: b.y_title.clone(),
        min: if empty { 0.0 } else { b.y_min },
        max: if empty { 0.0 } else { b.y_max },
        ast: y_ast,
    };
    let x_axis = XAxis {
        title: b.x_title.clone(),
        data: b.x.clone(),
        ast: x_ast,
    };
    let (title, title_ast) = match title {
        Some((t, id)) => (Some(t), Some(id)),
        None => (
            pre.front_matter.as_ref().and_then(|f| f.title.clone()),
            None,
        ),
    };
    let mut model = XyChartModel {
        horizontal,
        title,
        title_ast,
        acc_title,
        acc_descr,
        x_axis,
        y_axis,
        plots: b.plots,
        markdown_strings: Vec::new(),
    };
    // `markdownStrings`: the in-text title, the axis titles, the categories, the plot names and
    // the point labels, each once.
    let mut texts: Vec<&str> = Vec::new();
    texts.push(if model.title_ast.is_some() {
        model.title.as_deref().unwrap_or("")
    } else {
        ""
    });
    texts.push(&model.x_axis.title);
    texts.push(&model.y_axis.title);
    if let XData::Band(c) = &model.x_axis.data {
        texts.extend(c.iter().map(String::as_str));
    }
    for p in &model.plots {
        texts.push(&p.name);
        if let Some(l) = &p.point_labels {
            texts.extend(l.iter().map(String::as_str));
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for t in texts {
        if is_markdown_string(t) && seen.insert(t) {
            out.push(t.to_string());
        }
    }
    model.markdown_strings = out;
    model
}

/// `text.replace(/\n\s+/g, '\n')`.
fn collapse_indents(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' && chars.peek().is_some_and(|&d| is_js_space(d)) {
            while chars.peek().is_some_and(|&d| is_js_space(d)) {
                chars.next();
            }
        }
    }
    out
}
