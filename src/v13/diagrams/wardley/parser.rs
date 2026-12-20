//! The Wardley parser. Ports `src/parser/{tokens,lexer,parser,normalise,convert,ids,limits}.ts`
//! of `@mermaid-js/diagram-wardley` (diagnostics of severity warning are dropped).

use std::collections::HashMap;

use super::{
    Evolution, Flow, Label, Link, Node, NodeClass, Pipeline, Placed, Strategy, Trend, WardleyModel,
};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{is_space, Preprocessed};
use crate::v13::shared::parser::common_values::{
    acc_descr_value, acc_title_value, title_value, unquote,
};
use crate::v13::shared::parser::rule::{Scanner, Token, Tokens, EOF, NEWLINE};
use crate::{Error, Result};

const LBRACKET: u16 = 16;
const COMMA: u16 = 17;
const RBRACKET: u16 = 18;
const AT: u16 = 19;
const SLASH: u16 = 20;
const LPAREN: u16 = 21;
const RPAREN: u16 = 22;
const DASH: u16 = 23;
const LBRACE: u16 = 24;
const RBRACE: u16 = 25;
const DECIMAL: u16 = 26;
const ARROW: u16 = 27;
const LINK_PORT: u16 = 28;
const LINK_ARROW: u16 = 29;
const LINK_LABEL: u16 = 30;
const STRATEGY: u16 = 31;
const WARDLEY: u16 = 32;
const SIZE: u16 = 33;
const EVOLUTION: u16 = 34;
const ANCHOR: u16 = 35;
const COMPONENT: u16 = 36;
const LABEL: u16 = 37;
const INERTIA: u16 = 38;
const EVOLVE: u16 = 39;
const PIPELINE: u16 = 40;
const NOTE: u16 = 41;
const ANNOTATIONS: u16 = 42;
const ANNOTATION: u16 = 43;
const ACCELERATOR: u16 = 44;
const DEACCELERATOR: u16 = 45;
const NAME: u16 = 46;
const ACC_DESCR: u16 = 47;
const ACC_TITLE: u16 = 48;
const TITLE: u16 = 49;
const INT: u16 = 50;
const STRING: u16 = 51;
const ID: u16 = 52;
/// Trivia: blanks, comments, directives, YAML blocks.
const SKIP: u16 = u16::MAX;

const KEYWORDS: [(&str, u16); 13] = [
    ("size", SIZE),
    ("evolution", EVOLUTION),
    ("anchor", ANCHOR),
    ("component", COMPONENT),
    ("label", LABEL),
    ("inertia", INERTIA),
    ("evolve", EVOLVE),
    ("pipeline", PIPELINE),
    ("note", NOTE),
    ("annotations", ANNOTATIONS),
    ("annotation", ANNOTATION),
    ("accelerator", ACCELERATOR),
    ("deaccelerator", DEACCELERATOR),
];
const STRATEGIES: [&str; 4] = ["build", "buy", "outsource", "market"];

fn is_letter(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn is_name_char(c: u8) -> bool {
    is_word(c) || matches!(c, b'(' | b')' | b'&')
}

/// `WardleyLexer`, over `text` (the source with a line break appended).
struct Lexer<'a> {
    s: Scanner<'a>,
    b: &'a [u8],
    seen: bool,
}

impl Lexer<'_> {
    fn at(&self, i: usize) -> u8 {
        self.b.get(i).copied().unwrap_or(0)
    }

    fn starts(&self, p: usize, w: &str) -> bool {
        self.s.text[p..].starts_with(w)
    }

    fn scan(&self, p: usize) -> Option<(u16, usize)> {
        let c = self.b[p];
        if let Some(t) = self.symbols(p, c) {
            return Some(t);
        }
        if let Some(t) = self.words(p) {
            return Some(t);
        }
        if is_letter(c) {
            if let Some(t) = self.name(p) {
                return Some(t);
            }
        }
        if c == b' ' || c == b'\t' {
            return Some((SKIP, self.s.blanks(p)));
        }
        if let Some(t) = self.accessibility(p) {
            return Some(t);
        }
        self.common(p, c)
    }

    fn symbols(&self, p: usize, c: u8) -> Option<(u16, usize)> {
        let punct = match c {
            b'[' => LBRACKET,
            b',' => COMMA,
            b']' => RBRACKET,
            b'@' => AT,
            b'/' => SLASH,
            b'(' => LPAREN,
            b')' => RPAREN,
            b'{' => LBRACE,
            b'}' => RBRACE,
            _ => 0,
        };
        if punct != 0 {
            return Some((punct, p + 1));
        }
        match c {
            b'-' => {
                if self.at(p + 1) == b'>' {
                    return Some((ARROW, p + 2));
                }
                if self.starts(p + 1, "->") {
                    return Some((LINK_ARROW, p + 3));
                }
                if self.starts(p + 1, ".->") {
                    return Some((LINK_ARROW, p + 4));
                }
                if let Some((true, e)) = self.yaml(p) {
                    return Some((SKIP, e));
                }
                Some((DASH, p + 1))
            }
            b'0'..=b'9' => {
                let d = self.s.digits(p);
                (self.at(d) == b'.' && self.at(d + 1).is_ascii_digit())
                    .then(|| (DECIMAL, self.s.digits(d + 1)))
            }
            b'+' => self.plus(p),
            b'>' => Some((LINK_ARROW, p + 1)),
            b';' if !matches!(self.at(p + 1), b'\n' | b'\r') => {
                Some((LINK_LABEL, self.line_end(p + 1)))
            }
            _ => None,
        }
    }

    fn yaml(&self, p: usize) -> Option<(bool, usize)> {
        match self.s.trivia(p) {
            Some((false, e)) if e > p => Some((true, e)),
            _ => None,
        }
    }

    fn line_end(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.b.len() && !matches!(self.b[j], b'\n' | b'\r') {
            j += 1;
        }
        j
    }

    fn plus(&self, p: usize) -> Option<(u16, usize)> {
        let c = self.at(p + 1);
        if c == b'<' {
            return Some((
                LINK_PORT,
                if self.at(p + 2) == b'>' { p + 3 } else { p + 2 },
            ));
        }
        if c == b'>' {
            return Some((LINK_PORT, p + 2));
        }
        if c != b'\'' {
            return None;
        }
        let q = p + 2 + self.s.text.get(p + 2..)?.find('\'')?;
        match self.at(q + 1) {
            b'<' => Some((
                LINK_ARROW,
                if self.at(q + 2) == b'>' { q + 3 } else { q + 2 },
            )),
            b'>' => Some((LINK_ARROW, q + 2)),
            _ => None,
        }
    }

    fn words(&self, p: usize) -> Option<(u16, usize)> {
        for w in STRATEGIES {
            if self.starts(p, w) {
                return Some((STRATEGY, p + w.len()));
            }
        }
        if self.starts(p, "wardley-beta") {
            return Some((WARDLEY, p + 12));
        }
        if !self.seen && self.starts(p, "wardley") {
            let next = self.at(p + 7);
            if !is_word(next) && next != b'-' {
                return Some((WARDLEY, p + 7));
            }
        }
        KEYWORDS
            .iter()
            .find(|(w, _)| self.starts(p, w))
            .map(|&(w, k)| (k, p + w.len()))
    }

    fn name_chars(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.b.len() {
            let c = self.b[j];
            if is_name_char(c) || (c == b'-' && self.at(j + 1) != b'>') {
                j += 1;
            } else {
                break;
            }
        }
        j
    }

    fn name(&self, p: usize) -> Option<(u16, usize)> {
        if self.starts(p, "accTitle") || self.starts(p, "accDescr") {
            return None;
        }
        if self.starts(p, "title") && self.s.text[p + 5..].chars().next().is_some_and(is_space) {
            return None;
        }
        let mut end = self.name_chars(p + 1);
        loop {
            let b = self.s.blanks(end);
            let c = self.at(b);
            if b == end || !(is_letter(c) || c == b'(') {
                break;
            }
            end = self.name_chars(b + 1);
        }
        Some((NAME, end))
    }

    fn accessibility(&self, p: usize) -> Option<(u16, usize)> {
        use crate::v13::shared::parser::rule::{ACC_DESCR as A_D, ACC_TITLE as A_T, TITLE as T_T};
        if !(self.starts(p, "acc") || self.starts(p, "title")) {
            return None;
        }
        let (k, e) = self.s.accessibility(p)?;
        Some((
            match k {
                A_D => ACC_DESCR,
                A_T => ACC_TITLE,
                T_T => TITLE,
                _ => return None,
            },
            e,
        ))
    }

    fn common(&self, p: usize, c: u8) -> Option<(u16, usize)> {
        if c.is_ascii_digit() {
            if c == b'0' {
                return Some((INT, p + 1));
            }
            let d = self.s.digits(p);
            if self.at(d) != b'.' {
                return Some((INT, d));
            }
            if d - p >= 2 {
                return Some((INT, d - 1));
            }
        }
        if c == b'"' || c == b'\'' {
            if let Some(e) = self.s.string(p) {
                return Some((STRING, e));
            }
        }
        if is_word(c) {
            // `idEnd`.
            let mut j = p + 1;
            let mut end = j;
            while j < self.b.len() {
                if is_word(self.b[j]) {
                    j += 1;
                    end = j;
                } else if self.b[j] == b'-' {
                    j += 1;
                } else {
                    break;
                }
            }
            return Some((ID, end));
        }
        if matches!(c, b'\n' | b'\r') {
            return Some((NEWLINE, p + self.s.newline(p)));
        }
        if c == b'%' && self.at(p + 1) == b'%' {
            if let Some((false, e)) = self.s.trivia(p) {
                return Some((SKIP, e));
            }
        }
        None
    }
}

/// Lexes the body: the source with a line break appended, its leading spaces skipped.
fn lex(src: &str, from: usize) -> std::result::Result<Vec<Token>, usize> {
    let text = format!("{src}\n");
    let mut lx = Lexer {
        s: Scanner { text: &text },
        b: text.as_bytes(),
        seen: false,
    };
    let mut p = from;
    p += src[from..]
        .find(|c: char| !is_space(c))
        .unwrap_or(src.len() - from);
    let mut out = Vec::new();
    while p < text.len() {
        let Some((kind, end)) = lx.scan(p).filter(|&(_, e)| e > p) else {
            return Err(p.min(src.len()));
        };
        if kind != SKIP {
            out.push(Token {
                kind,
                start: p.min(src.len()),
                end: end.min(src.len()),
            });
            if kind != NEWLINE {
                lx.seen = true;
            }
        }
        p = end;
    }
    out.push(Token {
        kind: EOF,
        start: src.len(),
        end: src.len(),
    });
    Ok(out)
}

/// `WardleyName`.
struct Name {
    value: String,
    drawn: Label,
}

/// `quotedLabel`.
fn quoted_label(raw: &str) -> Label {
    let text = unquote(raw);
    if raw.starts_with('"') {
        if let Some(inner) = text
            .strip_prefix('`')
            .and_then(|t| t.strip_suffix('`'))
            .filter(|t| !t.contains('`'))
        {
            return Label {
                text: inner.to_string(),
                markdown: true,
            };
        }
    }
    Label {
        text,
        markdown: false,
    }
}

/// `idEscaper()`: `%>@#` as `%XX`.
fn esc(name: &str) -> String {
    if !name.contains(['%', '>', '@', '#']) {
        return name.to_string();
    }
    let mut out = String::with_capacity(name.len() + 6);
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '>' => out.push_str("%3E"),
            '@' => out.push_str("%40"),
            '#' => out.push_str("%23"),
            c => out.push(c),
        }
    }
    out
}

struct Stage {
    name: Name,
    boundary: Option<f64>,
    second: Option<Name>,
}

struct PipelineChild {
    name: Name,
    evolution: f64,
    label: Option<(f64, f64)>,
}

/// The statements `normalise` reads.
enum Statement {
    Size(f64, f64),
    Evolution(Vec<Stage>, String),
    Anchor(Name, f64, f64),
    Component {
        name: Name,
        vis: f64,
        evo: f64,
        label: Option<(f64, f64)>,
        strategy: Option<Strategy>,
        inertia: bool,
    },
    Link {
        from: Name,
        to: Name,
        from_port: Option<String>,
        to_port: Option<String>,
        arrow: Option<String>,
        link_label: Option<String>,
        ast: String,
    },
    Evolve(Name, f64, String),
    Pipeline(Name, Vec<PipelineChild>, String),
    Note(Placed),
    Annotations(f64, f64, String),
    Annotation(Placed),
    Accelerator(Placed, bool),
}

struct Parser<'a> {
    src: &'a str,
    t: Tokens<'a>,
}

type Step<T> = std::result::Result<T, Error>;

impl<'a> Parser<'a> {
    fn fail(&self) -> Error {
        syntax_error(
            self.src,
            self.t.token().start,
            "Unexpected token in a Wardley map",
        )
    }

    fn kind(&self) -> u16 {
        self.t.kind()
    }

    fn kind_at(&self, j: usize) -> u16 {
        self.t.tokens.get(j).map_or(EOF, |t| t.kind)
    }

    fn expect(&mut self, k: u16) -> Step<usize> {
        self.t.accept(k).ok_or_else(|| self.fail())
    }

    fn eol(&mut self) -> Step<()> {
        match self.kind() {
            EOF => Ok(()),
            NEWLINE => {
                self.t.i += 1;
                Ok(())
            }
            _ => Err(self.fail()),
        }
    }

    fn num(&self, j: usize) -> f64 {
        self.t.raw(j).parse().unwrap_or(f64::NAN)
    }

    fn number(&mut self, k: u16) -> Step<f64> {
        let j = self.expect(k)?;
        Ok(self.num(j))
    }

    fn coordinate(&mut self) -> Step<f64> {
        match self.kind() {
            DECIMAL | INT => {
                self.t.i += 1;
                Ok(self.num(self.t.i - 1))
            }
            _ => Err(self.fail()),
        }
    }

    fn coordinates(&mut self) -> Step<(f64, f64)> {
        self.expect(LBRACKET)?;
        let v = self.number(DECIMAL)?;
        self.expect(COMMA)?;
        let e = self.number(DECIMAL)?;
        self.expect(RBRACKET)?;
        Ok((v, e))
    }

    fn name(&mut self) -> Step<Name> {
        let k = self.kind();
        if !matches!(k, STRING | ID | NAME) {
            return Err(self.fail());
        }
        let raw = self.t.raw(self.t.i);
        self.t.i += 1;
        Ok(if k == STRING {
            Name {
                value: unquote(raw),
                drawn: quoted_label(raw),
            }
        } else {
            Name {
                value: raw.to_string(),
                drawn: Label::plain(raw),
            }
        })
    }

    fn label_offset(&mut self) -> Step<(f64, f64)> {
        self.t.i += 1;
        self.expect(LBRACKET)?;
        let sx = if self.t.accept(DASH).is_some() {
            -1.0
        } else {
            1.0
        };
        let x = self.number(INT)?;
        self.expect(COMMA)?;
        let sy = if self.t.accept(DASH).is_some() {
            -1.0
        } else {
            1.0
        };
        let y = self.number(INT)?;
        self.expect(RBRACKET)?;
        Ok((sx * x, sy * y))
    }

    fn stage(&mut self) -> Step<Stage> {
        let name = self.name()?;
        let boundary = if self.t.accept(AT).is_some() {
            Some(self.number(DECIMAL)?)
        } else {
            None
        };
        let second = if self.t.accept(SLASH).is_some() {
            Some(self.name()?)
        } else {
            None
        };
        Ok(Stage {
            name,
            boundary,
            second,
        })
    }
}

/// The parse's own results besides the statements.
struct Texts {
    title: String,
    drawn_title: Option<Label>,
    title_ast: Option<String>,
    acc_title: String,
    acc_descr: String,
}

/// `parseWardley`.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<WardleyModel> {
    let tokens = lex(src, pre.body_start)
        .map_err(|at| syntax_error(src, at, "Unexpected character in a Wardley map"))?;
    let mut p = Parser {
        src,
        t: Tokens::new(src, tokens),
    };
    p.t.skip_newlines();
    p.expect(WARDLEY)?;
    let mut texts = Texts {
        title: String::new(),
        drawn_title: None,
        title_ast: None,
        acc_title: String::new(),
        acc_descr: String::new(),
    };
    let mut statements: Vec<Statement> = Vec::new();
    let mut notes = 0u32;
    loop {
        let k = p.kind();
        match k {
            EOF => break,
            NEWLINE => {
                p.t.i += 1;
                continue;
            }
            TITLE | ACC_TITLE | ACC_DESCR => {
                let raw = p.t.raw(p.t.i);
                p.t.i += 1;
                match k {
                    TITLE => {
                        texts.title = title_value(raw);
                        texts.title_ast = Some(p.t.id("title"));
                        texts.drawn_title = Some(Label::plain(title_value(raw)));
                    }
                    ACC_TITLE => {
                        texts.acc_title = acc_title_value(raw);
                        p.t.id("accTitle");
                    }
                    _ => {
                        texts.acc_descr = acc_descr_value(raw);
                        p.t.id("accDescr");
                    }
                }
                p.eol()?;
            }
            SIZE => {
                p.t.i += 1;
                p.expect(LBRACKET)?;
                let w = p.number(INT)?;
                p.expect(COMMA)?;
                let h = p.number(INT)?;
                p.expect(RBRACKET)?;
                p.eol()?;
                p.t.id("size");
                statements.push(Statement::Size(w, h));
            }
            EVOLUTION => {
                p.t.i += 1;
                let mut stages = vec![p.stage()?];
                p.expect(ARROW)?;
                stages.push(p.stage()?);
                while p.t.accept(ARROW).is_some() {
                    stages.push(p.stage()?);
                }
                p.eol()?;
                let id = p.t.id("evolution");
                statements.push(Statement::Evolution(stages, id));
            }
            ANCHOR => {
                p.t.i += 1;
                let name = p.name()?;
                let (v, e) = p.coordinates()?;
                p.eol()?;
                p.t.id(&format!("node:{}", esc(&name.value)));
                statements.push(Statement::Anchor(name, v, e));
            }
            COMPONENT => {
                p.t.i += 1;
                let name = p.name()?;
                let (vis, evo) = p.coordinates()?;
                let label = if p.kind() == LABEL {
                    Some(p.label_offset()?)
                } else {
                    None
                };
                let mut strategy = None;
                if p.kind() == LPAREN && p.kind_at(p.t.i + 1) == STRATEGY {
                    p.t.i += 1;
                    strategy = Some(match p.t.raw(p.t.i) {
                        "build" => Strategy::Build,
                        "buy" => Strategy::Buy,
                        "outsource" => Strategy::Outsource,
                        _ => Strategy::Market,
                    });
                    p.t.i += 1;
                    p.expect(RPAREN)?;
                }
                let mut inertia = false;
                if p.kind() == INERTIA {
                    p.t.i += 1;
                    inertia = true;
                } else if p.kind() == LPAREN && p.kind_at(p.t.i + 1) == INERTIA {
                    p.t.i += 2;
                    p.expect(RPAREN)?;
                    inertia = true;
                }
                p.eol()?;
                p.t.id(&format!("node:{}", esc(&name.value)));
                statements.push(Statement::Component {
                    name,
                    vis,
                    evo,
                    label,
                    strategy,
                    inertia,
                });
            }
            EVOLVE => {
                p.t.i += 1;
                let name = p.name()?;
                let target = p.number(DECIMAL)?;
                p.eol()?;
                let id = p.t.id(&format!("evolve:{}", esc(&name.value)));
                statements.push(Statement::Evolve(name, target, id));
            }
            PIPELINE => {
                p.t.i += 1;
                let parent = p.name()?;
                p.expect(LBRACE)?;
                if p.kind() != EOF {
                    p.expect(NEWLINE)?;
                }
                let mut children = Vec::new();
                loop {
                    p.t.skip_newlines();
                    match p.kind() {
                        RBRACE => {
                            if children.is_empty() {
                                return Err(p.fail());
                            }
                            p.t.i += 1;
                            break;
                        }
                        COMPONENT => {
                            p.t.i += 1;
                            let name = p.name()?;
                            p.expect(LBRACKET)?;
                            let evolution = p.number(DECIMAL)?;
                            p.expect(RBRACKET)?;
                            let label = if p.kind() == LABEL {
                                Some(p.label_offset()?)
                            } else {
                                None
                            };
                            if p.kind() != EOF {
                                p.expect(NEWLINE)?;
                            }
                            p.t.id(&format!(
                                "node:{}",
                                esc(&format!("{}_{}", parent.value, name.value))
                            ));
                            children.push(PipelineChild {
                                name,
                                evolution,
                                label,
                            });
                        }
                        _ => return Err(p.fail()),
                    }
                }
                let id = p.t.id(&format!("pipeline:{}", esc(&parent.value)));
                statements.push(Statement::Pipeline(parent, children, id));
                p.eol()?;
            }
            NOTE => {
                p.t.i += 1;
                let j = p.expect(STRING)?;
                let raw = p.t.raw(j);
                let (v, e) = p.coordinates()?;
                p.eol()?;
                notes += 1;
                statements.push(Statement::Note(Placed {
                    name: unquote(raw),
                    drawn: quoted_label(raw),
                    x: e,
                    y: v,
                    ast: format!("note:{notes}"),
                    number: 0.0,
                }));
            }
            ANNOTATIONS => {
                p.t.i += 1;
                p.expect(LBRACKET)?;
                let v = p.coordinate()?;
                p.expect(COMMA)?;
                let e = p.coordinate()?;
                p.expect(RBRACKET)?;
                p.eol()?;
                let id = p.t.id("annotations");
                statements.push(Statement::Annotations(v, e, id));
            }
            ANNOTATION => {
                p.t.i += 1;
                let n = p.number(INT)?;
                p.expect(COMMA)?;
                p.expect(LBRACKET)?;
                let v = p.coordinate()?;
                p.expect(COMMA)?;
                let e = p.coordinate()?;
                p.expect(RBRACKET)?;
                let j = p.expect(STRING)?;
                let raw = p.t.raw(j);
                p.eol()?;
                let id = p.t.id(&format!(
                    "annotation:{}",
                    esc(&crate::v13::core::svg::js_number(n))
                ));
                statements.push(Statement::Annotation(Placed {
                    name: unquote(raw),
                    drawn: quoted_label(raw),
                    x: e,
                    y: v,
                    ast: id,
                    number: n,
                }));
            }
            ACCELERATOR | DEACCELERATOR => {
                p.t.i += 1;
                let name = p.name()?;
                let (v, e) = p.coordinates()?;
                p.eol()?;
                let word = if k == ACCELERATOR {
                    "accelerator"
                } else {
                    "deaccelerator"
                };
                let id = p.t.id(&format!("{word}:{}", esc(&name.value)));
                statements.push(Statement::Accelerator(
                    Placed {
                        name: name.value,
                        drawn: name.drawn,
                        x: e,
                        y: v,
                        ast: id,
                        number: 0.0,
                    },
                    k == ACCELERATOR,
                ));
            }
            STRING | ID | NAME => {
                let from = p.name()?;
                let from_port = p.t.accept(LINK_PORT).map(|j| p.t.raw(j).to_string());
                let mut arrow = None;
                if matches!(p.kind(), LINK_ARROW | ARROW) {
                    arrow = Some(p.t.raw(p.t.i).to_string());
                    p.t.i += 1;
                }
                let to = p.name()?;
                let to_port = p.t.accept(LINK_PORT).map(|j| p.t.raw(j).to_string());
                let link_label = p
                    .t
                    .accept(LINK_LABEL)
                    .map(|j| crate::v13::core::svg::style::js_trim(&p.t.raw(j)[1..]).to_string());
                p.eol()?;
                let ast =
                    p.t.id(&format!("link:{}->{}", esc(&from.value), esc(&to.value)));
                statements.push(Statement::Link {
                    from,
                    to,
                    from_port,
                    to_port,
                    arrow,
                    link_label,
                    ast,
                });
            }
            _ => return Err(p.fail()),
        }
    }
    normalise(src, statements, texts, pre, limits)
}

/// `toPercent`, failing out of range (`WARDLEY_OUT_OF_RANGE`).
fn percent(src: &str, value: f64) -> Result<f64> {
    let p = if value <= 1.0 { value * 100.0 } else { value };
    if !(0.0..=100.0).contains(&p) {
        return Err(syntax_error(
            src,
            0,
            format!(
                "A coordinate must be between 0-1 (decimal) or 0-100 (percentage). Received: {}",
                crate::v13::core::svg::js_number(value)
            ),
        ));
    }
    Ok(p)
}

/// `portFlow`.
fn port_flow(port: Option<&str>) -> Option<Flow> {
    match port? {
        "+<>" => Some(Flow::Bidirectional),
        "+<" => Some(Flow::Backward),
        "+>" => Some(Flow::Forward),
        _ => None,
    }
}

/// `arrowFlow`: the flow and the label of a `+…` arrow.
fn arrow_flow(arrow: Option<&str>) -> (Option<Flow>, Option<String>) {
    let Some(a) = arrow.filter(|a| a.starts_with('+')) else {
        return (None, None);
    };
    let label = if a.as_bytes().get(1) == Some(&b'\'') {
        a[2..].find('\'').map(|q| a[2..2 + q].to_string())
    } else {
        None
    };
    let flow = if a.contains("<>") {
        Some(Flow::Bidirectional)
    } else if a.contains('<') {
        Some(Flow::Backward)
    } else if a.contains('>') {
        Some(Flow::Forward)
    } else {
        None
    };
    (flow, label)
}

fn trimmed(name: &Name) -> Label {
    if name.drawn.markdown {
        name.drawn.clone()
    } else {
        Label::plain(crate::v13::core::svg::style::js_trim(&name.drawn.text))
    }
}

fn written(l: &Label) -> String {
    if l.markdown {
        format!("`{}`", l.text)
    } else {
        l.text.clone()
    }
}

/// `stageLabel`.
fn stage_label(s: &Stage) -> Label {
    let first = trimmed(&s.name);
    let Some(second) = &s.second else {
        return first;
    };
    let second = trimmed(second);
    if first.markdown && second.markdown {
        return Label {
            text: format!("{} / {}", first.text, second.text),
            markdown: true,
        };
    }
    Label::plain(format!("{} / {}", written(&first), written(&second)))
}

/// `WardleyNodes`: nodes by id in insertion order.
#[derive(Default)]
struct Nodes {
    list: Vec<Node>,
    index: HashMap<String, usize>,
}

impl Nodes {
    fn get(&self, id: &str) -> Option<&Node> {
        self.index.get(id).map(|&i| &self.list[i])
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.index.get(id).map(|&i| &mut self.list[i])
    }

    /// `add`: a new node, or the existing one updated (its offsets kept when not given).
    fn add(&mut self, n: Node) {
        match self.index.get(&n.id) {
            Some(&i) => {
                let old = &mut self.list[i];
                let ox = n.label_offset_x.or(old.label_offset_x);
                let oy = n.label_offset_y.or(old.label_offset_y);
                let (in_pipeline, parent) = (old.in_pipeline, old.is_pipeline_parent);
                *old = Node {
                    label_offset_x: ox,
                    label_offset_y: oy,
                    in_pipeline,
                    is_pipeline_parent: parent,
                    ..n
                };
            }
            None => {
                self.index.insert(n.id.clone(), self.list.len());
                self.list.push(n);
            }
        }
    }

    /// `resolve`: an id, else the first node with that label.
    fn resolve(&self, name: &str) -> String {
        if self.index.contains_key(name) {
            return name.to_string();
        }
        self.list
            .iter()
            .find(|n| n.label == name)
            .map_or_else(|| name.to_string(), |n| n.id.clone())
    }
}

fn node(id: String, label: String, drawn: Label, x: f64, y: f64, class: NodeClass) -> Node {
    Node {
        ast: format!("node:{}", esc(&id)),
        id,
        label,
        drawn,
        x,
        y,
        class,
        label_offset_x: None,
        label_offset_y: None,
        inertia: false,
        strategy: None,
        in_pipeline: false,
        is_pipeline_parent: false,
    }
}

/// `normalise`: the model from the statements.
fn normalise(
    src: &str,
    all: Vec<Statement>,
    texts: Texts,
    pre: &Preprocessed,
    limits: &Limits,
) -> Result<WardleyModel> {
    // `checkLimits`.
    let (mut nodes_n, mut edges_n) = (0usize, 0usize);
    for s in &all {
        match s {
            Statement::Anchor(..) | Statement::Component { .. } => nodes_n += 1,
            Statement::Pipeline(_, c, _) => nodes_n += c.len(),
            Statement::Link { .. } => edges_n += 1,
            _ => {}
        }
        if nodes_n > limits.max_nodes {
            return Err(limit_error(format!(
                "The diagram has more than {} anchors and components.",
                limits.max_nodes
            )));
        }
        if edges_n > limits.max_edges {
            return Err(limit_error(format!(
                "The diagram has more than {} links.",
                limits.max_edges
            )));
        }
    }
    let mut size = None;
    let mut evolution = None;
    for s in &all {
        match s {
            Statement::Size(w, h) => size = Some((*w, *h)),
            Statement::Evolution(stages, id) => {
                evolution = Some(Evolution {
                    stages: stages
                        .iter()
                        .map(|s| {
                            let first = s.name.value.trim();
                            match &s.second {
                                Some(n) => format!("{first} / {}", n.value.trim()),
                                None => first.to_string(),
                            }
                        })
                        .collect(),
                    drawn: stages.iter().map(stage_label).collect(),
                    boundaries: stages.iter().filter_map(|s| s.boundary).collect(),
                    ast: id.clone(),
                })
            }
            _ => {}
        }
    }
    let mut nodes = Nodes::default();
    for s in &all {
        if let Statement::Anchor(name, v, e) = s {
            nodes.add(node(
                name.value.clone(),
                name.value.clone(),
                name.drawn.clone(),
                percent(src, *e)?,
                percent(src, *v)?,
                NodeClass::Anchor,
            ));
        }
    }
    for s in &all {
        if let Statement::Component {
            name,
            vis,
            evo,
            label,
            strategy,
            inertia,
        } = s
        {
            let mut n = node(
                name.value.clone(),
                name.value.clone(),
                name.drawn.clone(),
                percent(src, *evo)?,
                percent(src, *vis)?,
                NodeClass::Component,
            );
            n.label_offset_x = label.map(|l| l.0);
            n.label_offset_y = label.map(|l| l.1);
            n.inertia = *inertia;
            n.strategy = *strategy;
            nodes.add(n);
        }
    }
    let mut notes = Vec::new();
    for s in &all {
        if let Statement::Note(n) = s {
            let mut n = n.clone();
            n.x = percent(src, n.x)?;
            n.y = percent(src, n.y)?;
            notes.push(n);
        }
    }
    // `pipelines`.
    let mut pipelines: Vec<Pipeline> = Vec::new();
    for s in &all {
        let Statement::Pipeline(parent, children, id) = s else {
            continue;
        };
        let pv = &parent.value;
        let Some(parent_y) = nodes.get(pv).map(|n| n.y) else {
            return Err(syntax_error(
                src,
                0,
                format!("Pipeline \"{pv}\" must reference an existing component with coordinates."),
            ));
        };
        let at = match pipelines.iter().position(|p| &p.node == pv) {
            Some(i) => {
                pipelines[i].components.clear();
                pipelines[i].ast = id.clone();
                i
            }
            None => {
                pipelines.push(Pipeline {
                    node: pv.clone(),
                    components: Vec::new(),
                    ast: id.clone(),
                });
                pipelines.len() - 1
            }
        };
        if let Some(n) = nodes.get_mut(pv) {
            n.is_pipeline_parent = true;
        }
        for c in children {
            let cid = format!("{pv}_{}", c.name.value);
            let mut n = node(
                cid.clone(),
                c.name.value.clone(),
                c.name.drawn.clone(),
                percent(src, c.evolution)?,
                parent_y,
                NodeClass::PipelineComponent,
            );
            n.label_offset_x = c.label.map(|l| l.0);
            n.label_offset_y = c.label.map(|l| l.1);
            nodes.add(n);
            if let Some(n) = nodes.get_mut(&cid) {
                n.in_pipeline = true;
            }
            pipelines[at].components.push(cid);
        }
    }
    let mut links = Vec::new();
    for s in &all {
        let Statement::Link {
            from,
            to,
            from_port,
            to_port,
            arrow,
            link_label,
            ast,
        } = s
        else {
            continue;
        };
        let a = arrow.as_deref();
        let dashed = a.is_some_and(|a| a.contains("-.->") || a.contains(".-."));
        let (arrow_f, arrow_label) = arrow_flow(a);
        let flow = port_flow(from_port.as_deref())
            .or(port_flow(to_port.as_deref()))
            .or(arrow_f);
        let label = arrow_label.clone().or(link_label.clone());
        links.push(Link {
            source: nodes.resolve(&from.value),
            target: nodes.resolve(&to.value),
            dashed,
            drawn: label.map(Label::plain),
            flow,
            ast: ast.clone(),
        });
    }
    let mut trends: Vec<Trend> = Vec::new();
    for s in &all {
        let Statement::Evolve(name, target, id) = s else {
            continue;
        };
        let Some(y) = nodes.get(&name.value).map(|n| n.y) else {
            continue;
        };
        let t = Trend {
            node: name.value.clone(),
            target_x: percent(src, *target)?,
            target_y: y,
            ast: id.clone(),
        };
        match trends.iter_mut().find(|x| x.node == t.node) {
            Some(x) => *x = t,
            None => trends.push(t),
        }
    }
    let mut annotations_box = None;
    for s in &all {
        if let Statement::Annotations(v, e, id) = s {
            annotations_box = Some((percent(src, *e)?, percent(src, *v)?, id.clone()));
            break;
        }
    }
    let mut annotations = Vec::new();
    let (mut accelerators, mut deaccelerators) = (Vec::new(), Vec::new());
    for s in &all {
        if let Statement::Annotation(a) = s {
            let mut a = a.clone();
            a.x = percent(src, a.x)?;
            a.y = percent(src, a.y)?;
            annotations.push(a);
        }
    }
    for s in &all {
        if let Statement::Accelerator(a, acc) = s {
            let mut a = a.clone();
            a.x = percent(src, a.x)?;
            a.y = percent(src, a.y)?;
            if *acc {
                accelerators.push(a);
            } else {
                deaccelerators.push(a);
            }
        }
    }
    let (drawn_title, title_ast) = if !texts.title.is_empty() {
        (texts.drawn_title, texts.title_ast)
    } else {
        match pre.front_matter.as_ref().and_then(|f| f.title.clone()) {
            Some(t) if !t.is_empty() => (Some(Label::plain(t)), None),
            _ => (None, None),
        }
    };
    Ok(WardleyModel {
        nodes: nodes.list,
        links,
        trends,
        pipelines,
        notes,
        annotations,
        annotations_box,
        accelerators,
        deaccelerators,
        evolution,
        size,
        drawn_title,
        title_ast,
        acc_title: texts.acc_title,
        acc_descr: texts.acc_descr,
    })
}
