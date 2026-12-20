//! Block diagram parser.
//!
//! Mermaid 12.3 parses block diagrams with a Jison grammar (`block.jison`).
//! The LALR tables are Mermaid's own (see [`super::tables`]), run by
//! [`crate::jison`]; this module ports the lexer rule by rule, the
//! productions' actions, and `BlockDB.populateBlockDatabase`.

use std::collections::HashMap;

use super::tables::{sym, TABLES};
use super::{Block, ClassDef, Edge, Node};
use crate::config::DiagramConfig;
use crate::error::{Error, ErrorKind};
use crate::jison::{self, Failure, Grammar, Token};
use crate::source::{self, Prepared};
use crate::Result;

/// Parses a block diagram source (front matter and header included).
pub fn parse(src: &str) -> Result<Block> {
    let split = source::split(src);
    if split.lines.is_empty() {
        return Err(Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"));
    }
    let config =
        DiagramConfig::from_source(split.front_matter.as_deref(), &split.directives, "block");
    let statements = statements(src)?;
    let mut db = Db::new(config);
    db.populate(statements, 0)
        .map_err(|m| Error::new(ErrorKind::Syntax, 1, 1, m))?;
    db.check_columns()
        .map_err(|m| Error::new(ErrorKind::Syntax, 1, 1, m))?;
    if sizing_calls(&db.nodes, 0) > MAX_SIZING_CALLS {
        return Err(Error::new(
            ErrorKind::LimitExceeded,
            1,
            1,
            "block diagram nesting is too deep to lay out",
        ));
    }
    Ok(Block {
        nodes: db.nodes,
        root: 0,
        edges: db.edges,
        classes: db.classes,
        config: db.config,
    })
}

/// The statements Mermaid's Jison grammar hands `populateBlockDatabase`, in source order (the
/// Mermaid 13 port builds its own model from them).
pub(crate) fn statements(src: &str) -> Result<Vec<V>> {
    let prepared = Prepared::new(src);
    let mut g = Parser {
        lexer: Lexer {
            s: &prepared.text,
            pos: 0,
            stack: vec![St::Initial],
            done: false,
        },
        ids: 0,
        hierarchy: None,
    };
    jison::parse(&TABLES, &mut g).map_err(|f| {
        let (pos, msg) = match f {
            Failure::Lex(p) => (p, "unrecognized text".to_string()),
            Failure::Parse(p, t) if t.is_empty() => (p, "unexpected end of input".to_string()),
            Failure::Parse(p, t) => (p, format!("unexpected `{t}`")),
            Failure::Action(m, p) => (p, m),
        };
        let (l, c) = prepared.line_col(pos);
        Error::new(ErrorKind::Syntax, l, c, msg)
    })?;
    Ok(g.hierarchy.take().unwrap_or_default())
}

/// The most `setBlockWidths` calls accepted (about 0.2 s of layout): 22
/// nested composites around one block.
const MAX_SIZING_CALLS: u64 = 1 << 24;

/// How many times Mermaid's `setBlockWidths` runs for `idx`: it sizes every
/// child twice, so the count doubles with each nesting level.
fn sizing_calls(nodes: &[Node], idx: usize) -> u64 {
    let mut stack = vec![(idx, 0usize)];
    let mut done: Vec<u64> = Vec::new();
    // Iterative post-order, so deep trees cannot overflow the stack.
    while let Some((n, next)) = stack.pop() {
        let children = &nodes[n].children;
        if next < children.len() {
            stack.push((n, next + 1));
            stack.push((children[next], 0));
            continue;
        }
        let below: u64 = done
            .drain(done.len() - children.len()..)
            .fold(0, u64::saturating_add);
        done.push(1u64.saturating_add(below.saturating_mul(2)));
    }
    done.pop().unwrap_or(1)
}

// ---------------------------------------------------------------------------
// Lexer

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum St {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    Str,
    MdString,
    Shape,
    BlockArrow,
    ArrowDir,
    LLabel,
    Class,
    ClassStyle,
    ClassDef,
    ClassDefId,
    StyleStmnt,
    StyleDefinition,
}

/// Rules tried in each state, in order (from the compiled lexer).
fn rules(st: St) -> &'static [u8] {
    match st {
        St::Initial => &[
            0, 1, 2, 3, 4, 5, 6, 7, 8, 11, 14, 15, 16, 17, 18, 19, 23, 26, 29, 31, 33, 36, 54, 55,
            56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 92, 93,
            94, 95, 96, 97, 98, 104,
        ],
        St::AccTitle => &[30],
        St::AccDescr => &[32],
        St::AccDescrMultiline => &[34, 35],
        St::Str => &[12, 13, 82, 83],
        St::MdString => &[9, 10, 78, 79],
        St::Shape => &[
            37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 77, 80,
        ],
        St::BlockArrow => &[76, 81, 84],
        St::ArrowDir => &[85, 86, 87, 88, 89, 90, 91],
        St::LLabel => &[99, 100, 101, 102, 103],
        St::Class => &[24],
        St::ClassStyle => &[25],
        St::ClassDef => &[20, 21],
        St::ClassDefId => &[22],
        St::StyleStmnt => &[27],
        St::StyleDefinition => &[28],
    }
}

/// JavaScript's `\s`.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// JavaScript's `\w`.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

struct Lexer<'a> {
    s: &'a [char],
    pos: usize,
    stack: Vec<St>,
    done: bool,
}

impl Lexer<'_> {
    fn state(&self) -> St {
        *self.stack.last().unwrap_or(&St::Initial)
    }

    fn push(&mut self, st: St) {
        self.stack.push(st);
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    fn at(&self, i: usize) -> Option<char> {
        self.s.get(self.pos + i).copied()
    }

    fn lit(&self, i: usize, text: &str) -> Option<usize> {
        let mut k = i;
        for c in text.chars() {
            if self.at(k) != Some(c) {
                return None;
            }
            k += 1;
        }
        Some(k)
    }

    /// `\b` after a word char at `i - 1`.
    fn boundary(&self, i: usize) -> bool {
        !self.at(i).is_some_and(is_word)
    }

    fn count(&self, i: usize, f: impl Fn(char) -> bool) -> usize {
        let mut k = i;
        while self.at(k).is_some_and(&f) {
            k += 1;
        }
        k - i
    }

    fn spaces(&self, i: usize) -> usize {
        i + self.count(i, is_space)
    }

    fn word_then(&self, word: &str) -> Option<usize> {
        let k = self.lit(0, word)?;
        self.boundary(k).then_some(k)
    }

    /// `(\w+)+((,\s*\w+)*)`.
    fn id_list(&self) -> Option<usize> {
        let n = self.count(0, is_word);
        if n == 0 {
            return None;
        }
        let mut k = n;
        loop {
            if self.at(k) != Some(',') {
                break;
            }
            let after = self.spaces(k + 1);
            let w = self.count(after, is_word);
            if w == 0 {
                break;
            }
            k = after + w;
        }
        Some(k)
    }

    /// `\s*[xo<]?` + body + `\s*`, where body is one of the link forms.
    fn link(&self, kind: u8) -> Option<usize> {
        let start = self.spaces(0);
        let try_from = |p: usize| -> Option<usize> {
            let end = match kind {
                // `--+[-xo>]`
                b'-' | b'=' => {
                    let c = if kind == b'-' { '-' } else { '=' };
                    let n = self.count(p, |x| x == c);
                    if n < 2 {
                        return None;
                    }
                    let heads = "xo>";
                    match self.at(p + n) {
                        Some(h) if heads.contains(h) => p + n + 1,
                        _ if n >= 3 => p + n,
                        _ => return None,
                    }
                }
                // `-?\.+-[xo>]?`
                b'.' => {
                    let attempt = |q: usize| -> Option<usize> {
                        let dots = self.count(q, |x| x == '.');
                        if dots == 0 || self.at(q + dots) != Some('-') {
                            return None;
                        }
                        let e = q + dots + 1;
                        Some(match self.at(e) {
                            Some('x' | 'o' | '>') => e + 1,
                            _ => e,
                        })
                    };
                    if self.at(p) == Some('-') {
                        attempt(p + 1).or_else(|| attempt(p))?
                    } else {
                        attempt(p)?
                    }
                }
                // `~~[\~]+`
                b'~' => {
                    let n = self.count(p, |x| x == '~');
                    if n < 3 {
                        return None;
                    }
                    p + n
                }
                // `--`, `==`, `-\.` (link starts)
                b's' => self.lit(p, "--")?,
                b'S' => self.lit(p, "==")?,
                b'd' => self.lit(p, "-.")?,
                _ => return None,
            };
            Some(self.spaces(end))
        };
        if kind != b'~' && matches!(self.at(start), Some('x' | 'o' | '<')) {
            if let Some(e) = try_from(start + 1) {
                return Some(e);
            }
        }
        try_from(start)
    }

    /// The length of rule `r`'s match at the cursor.
    fn matches(&self, r: u8) -> Option<usize> {
        let lit = |t: &str| self.lit(0, t);
        match r {
            0 => self.word_then("block-beta"),
            1 => lit("block:"),
            2 => self.word_then("block"),
            3 => Some(self.count(0, is_space)).filter(|&n| n > 0),
            4 => Some(self.count(0, |c| c == '\n')).filter(|&n| n > 0),
            5 => lit("\r\n").or_else(|| lit("\n")),
            6 => {
                let k = lit("columns")?;
                let k2 = self.spaces(k);
                if k2 == k {
                    return None;
                }
                let k3 = self.lit(k2, "auto")?;
                self.boundary(k3).then_some(k3)
            }
            7 => {
                let k = lit("columns")?;
                let k2 = self.spaces(k);
                let d = self.count(k2, |c| c.is_ascii_digit());
                (k2 > k && d > 0).then_some(k2 + d)
            }
            8 | 76 | 77 | 99 => lit("\"`"),
            9 | 78 => Some(self.count(0, |c| c != '`' && c != '"')).filter(|&n| n > 0),
            10 | 79 => lit("`\""),
            11 | 12 | 80 | 81 | 83 | 100 => lit("\""),
            13 => Some(self.count(0, |c| c != '"')),
            82 => Some(self.count(0, |c| c != '"')).filter(|&n| n > 0),
            14 => {
                let k = lit("space:")?;
                let d = self.count(k, |c| c.is_ascii_digit());
                (d > 0).then_some(k + d)
            }
            15 => self.word_then("space"),
            16 => self.word_then("default"),
            17 => self.word_then("linkStyle"),
            18 => self.word_then("interpolate"),
            19 | 23 | 26 => {
                let w = match r {
                    19 => "classDef",
                    23 => "class",
                    _ => "style",
                };
                let k = lit(w)?;
                let k2 = self.spaces(k);
                (k2 > k).then_some(k2)
            }
            20 => {
                let k = lit("DEFAULT")?;
                let k2 = self.spaces(k);
                (k2 > k).then_some(k2)
            }
            21 => {
                let n = self.count(0, is_word);
                if n == 0 {
                    return None;
                }
                // `\w+\s+` backtracks inside a word only when spaces follow.
                let k2 = self.spaces(n);
                (k2 > n).then_some(k2)
            }
            22 | 25 | 28 | 30 | 32 => Some(self.count(0, |c| c != '\n')),
            24 | 27 => self.id_list(),
            29 | 31 => {
                let k = lit(if r == 29 { "accTitle" } else { "accDescr" })?;
                let k = self.spaces(k);
                let k = self.lit(k, ":")?;
                Some(self.spaces(k))
            }
            33 => {
                let k = lit("accDescr")?;
                let k = self.spaces(k);
                let k = self.lit(k, "{")?;
                Some(self.spaces(k))
            }
            34 => lit("}"),
            35 => Some(self.count(0, |c| c != '}')),
            36 => {
                let k = lit("end")?;
                self.boundary(k).then(|| self.spaces(k))
            }
            37 | 58 => lit("((("),
            38 | 68 => lit(")))"),
            39 | 56 => lit("))"),
            40 => lit("}}"),
            41 => lit("}"),
            42 | 55 => lit("(-"),
            43 | 54 => lit("-)"),
            44 | 59 => lit("(("),
            45 => lit("]]"),
            46 | 64 => lit("("),
            47 => lit("])"),
            48 => lit("\\]"),
            49 => lit("/]"),
            50 => lit(")]"),
            51 | 57 => lit(")"),
            52 => lit("]>"),
            53 => lit("]"),
            60 => lit("{{"),
            61 => lit("{"),
            62 => lit(">"),
            63 => lit("(["),
            65 => lit("[["),
            66 => lit("[|"),
            67 => lit("[("),
            69 | 71 => lit("[\\"),
            70 => lit("[/"),
            72 => lit("["),
            73 => lit("<["),
            74 => Some(self.count(0, |c| {
                !matches!(
                    c,
                    '(' | '[' | '\n' | '-' | ')' | '{' | '}' | '<' | '>' | ':' | '='
                ) && !is_space(c)
            }))
            .filter(|&n| n > 0),
            75 => (self.pos >= self.s.len()).then_some(0),
            84 => {
                let k = lit("]>")?;
                let k = self.spaces(k);
                self.lit(k, "(")
            }
            85..=90 => {
                let mut k = 0;
                if self.at(0) == Some(',') {
                    k = 1;
                }
                let k = self.spaces(k);
                let w = ["right", "left", "x", "y", "up", "down"][usize::from(r - 85)];
                let k = self.lit(k, w)?;
                Some(self.spaces(k))
            }
            91 => {
                let k = lit(")")?;
                Some(self.spaces(k))
            }
            92 | 101 => self.link(b'-'),
            93 | 102 => self.link(b'='),
            94 | 103 => self.link(b'.'),
            95 => self.link(b'~'),
            96 => self.link(b's'),
            97 => self.link(b'S'),
            98 => self.link(b'd'),
            104 => {
                let k = lit(":")?;
                let d = self.count(k, |c| c.is_ascii_digit());
                (d > 0).then_some(k + d)
            }
            _ => None,
        }
    }

    fn lex(&mut self) -> std::result::Result<Token, usize> {
        loop {
            if self.done {
                return Ok(Token {
                    symbol: Some(sym::N_END),
                    text: String::new(),
                    pos: self.pos,
                });
            }
            if self.pos >= self.s.len() {
                self.done = true;
            }
            let found = rules(self.state())
                .iter()
                .find_map(|&r| self.matches(r).map(|n| (r, n)));
            let Some((rule, n)) = found else {
                if self.pos >= self.s.len() {
                    return Ok(Token {
                        symbol: Some(sym::N_END),
                        text: String::new(),
                        pos: self.pos,
                    });
                }
                return Err(self.pos);
            };
            let start = self.pos;
            let mut text: String = self.s[start..start + n].iter().collect();
            self.pos += n;
            let symbol: Option<Option<u16>> = match rule {
                0 | 2 => Some(Some(sym::BLOCK_DIAGRAM_KEY)),
                1 => Some(Some(sym::ID_BLOCK)),
                3 | 4 => None,
                5 => Some(Some(sym::NL)),
                6 => {
                    text = "-1".into();
                    Some(Some(sym::COLUMNS))
                }
                7 => {
                    text = text
                        .trim_start_matches("columns")
                        .trim_start_matches(is_space)
                        .to_string();
                    Some(Some(sym::COLUMNS))
                }
                8 | 76 | 77 | 99 => {
                    self.push(St::MdString);
                    None
                }
                9 => Some(None), // MD_STR is not a grammar symbol
                10 | 79 => {
                    self.pop();
                    None
                }
                11 | 80 | 81 => {
                    self.push(St::Str);
                    None
                }
                12 | 83 => {
                    self.pop();
                    None
                }
                13 => Some(Some(sym::STR)),
                82 | 78 => Some(None), // NODE_DESCR is not a grammar symbol
                14 => {
                    text = text["space:".len()..].to_string();
                    Some(Some(sym::SPACE_BLOCK))
                }
                15 => {
                    text = "1".into();
                    Some(Some(sym::SPACE_BLOCK))
                }
                16 => Some(Some(sym::DEFAULT)),
                17 | 18 => Some(None),
                19 => {
                    self.push(St::ClassDef);
                    Some(Some(sym::CLASSDEF))
                }
                20 => {
                    self.pop();
                    self.push(St::ClassDefId);
                    Some(None) // DEFAULT_CLASSDEF_ID
                }
                21 => {
                    self.pop();
                    self.push(St::ClassDefId);
                    Some(Some(sym::CLASSDEF_ID))
                }
                22 => {
                    self.pop();
                    Some(Some(sym::CLASSDEF_STYLEOPTS))
                }
                23 => {
                    self.push(St::Class);
                    Some(Some(sym::CLASS))
                }
                24 => {
                    self.pop();
                    self.push(St::ClassStyle);
                    Some(Some(sym::CLASSENTITY_IDS))
                }
                25 => {
                    self.pop();
                    Some(Some(sym::STYLECLASS))
                }
                26 => {
                    self.push(St::StyleStmnt);
                    Some(Some(sym::STYLE))
                }
                27 => {
                    self.pop();
                    self.push(St::StyleDefinition);
                    Some(Some(sym::STYLE_ENTITY_IDS))
                }
                28 => {
                    self.pop();
                    Some(Some(sym::STYLE_DEFINITION_DATA))
                }
                29 => {
                    self.push(St::AccTitle);
                    Some(None)
                }
                30 | 32 => {
                    self.pop();
                    Some(None)
                }
                31 => {
                    self.push(St::AccDescr);
                    Some(None)
                }
                33 => {
                    self.push(St::AccDescrMultiline);
                    None
                }
                34 => {
                    self.pop();
                    None
                }
                35 => Some(None),
                36 => Some(Some(sym::END)),
                37..=53 => {
                    self.pop();
                    Some(Some(sym::NODE_DEND))
                }
                54..=72 => {
                    self.push(St::Shape);
                    Some(Some(sym::NODE_DSTART))
                }
                73 => {
                    self.push(St::BlockArrow);
                    Some(Some(sym::BLOCK_ARROW_START))
                }
                74 => Some(Some(sym::NODE_ID)),
                75 => Some(Some(sym::EOF)),
                84 => {
                    self.push(St::ArrowDir);
                    None
                }
                85..=90 => {
                    if let Some(rest) = text.strip_prefix(',') {
                        text = rest.trim_start_matches(is_space).to_string();
                    }
                    Some(Some(sym::DIR))
                }
                91 => {
                    text = "]>".into();
                    self.pop();
                    self.pop();
                    Some(Some(sym::BLOCK_ARROW_END))
                }
                92..=95 => Some(Some(sym::LINK)),
                96..=98 => {
                    self.push(St::LLabel);
                    Some(Some(sym::START_LINK))
                }
                100 => {
                    self.push(St::Str);
                    Some(Some(sym::LINK_LABEL))
                }
                101..=103 => {
                    self.pop();
                    Some(Some(sym::LINK))
                }
                104 => {
                    text = text[1..].to_string();
                    Some(Some(sym::SIZE))
                }
                _ => None,
            };
            match symbol {
                None => {
                    if n == 0 && rule != 75 {
                        // An empty match that returns nothing would loop.
                        if self.pos >= self.s.len() {
                            continue;
                        }
                        return Err(self.pos);
                    }
                    continue;
                }
                Some(symbol) => {
                    return Ok(Token {
                        symbol,
                        text,
                        pos: start,
                    })
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Grammar values

/// A Jison value: a token's text, or the objects and arrays the actions
/// build.
#[derive(Debug, Clone, Default)]
pub(crate) enum V {
    #[default]
    None,
    Str(String),
    Obj(Box<Rec>),
    List(Vec<V>),
    Link(String, String),
}

impl V {
    fn s(&self) -> String {
        match self {
            V::Str(s) => s.clone(),
            _ => String::new(),
        }
    }

    fn rec(&self) -> Rec {
        match self {
            V::Obj(r) => (**r).clone(),
            _ => Rec::default(),
        }
    }

    fn list(self) -> Vec<V> {
        match self {
            V::List(l) => l,
            V::None => Vec::new(),
            v => vec![v],
        }
    }
}

/// A JavaScript object built by the grammar's actions.
#[derive(Debug, Clone, Default)]
pub(crate) struct Rec {
    pub(crate) id: Option<String>,
    pub(crate) label: Option<String>,
    pub(crate) kind: Option<String>,
    pub(crate) type_str: Option<String>,
    pub(crate) directions: Option<Vec<String>>,
    pub(crate) width_in_columns: Option<f64>,
    pub(crate) children: Option<Vec<V>>,
    pub(crate) start: Option<String>,
    pub(crate) end: Option<String>,
    pub(crate) thickness: String,
    pub(crate) pattern: String,
    pub(crate) arrow_end: String,
    pub(crate) arrow_start: String,
    pub(crate) width: Option<f64>,
    pub(crate) columns: Option<f64>,
    pub(crate) css: String,
    pub(crate) style_class: String,
    pub(crate) styles_str: String,
    /// The chain before an edge's first node (`a --> b` of `a --> b --> c`): v12 lost it (its
    /// edge starts at `undefined`), Mermaid 13 keeps it. Only the Mermaid 13 port reads it.
    pub(crate) chain: Option<Vec<V>>,
}

/// JavaScript's `parseInt` of a digit string.
fn parse_int(s: &str) -> f64 {
    let t = s.trim_start();
    let (neg, digits) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    match digits[..end].parse::<f64>() {
        Ok(v) if neg => -v,
        Ok(v) => v,
        Err(_) => f64::NAN,
    }
}

fn type_str_to_type(s: Option<&str>) -> String {
    match s.unwrap_or("") {
        "[]" => "square",
        "()" => "round",
        "(())" => "circle",
        ">]" => "rect_left_inv_arrow",
        "{}" => "diamond",
        "{{}}" => "hexagon",
        "([])" => "stadium",
        "[[]]" => "subroutine",
        "[()]" => "cylinder",
        "((()))" => "doublecircle",
        "[//]" => "lean_right",
        "[\\\\]" => "lean_left",
        "[/\\]" => "trapezoid",
        "[\\/]" => "inv_trapezoid",
        "<[]>" => "block_arrow",
        _ => "na",
    }
    .to_string()
}

fn edge_end(s: &str) -> String {
    match s.trim().chars().last() {
        Some('x') => "arrow_cross",
        Some('o') => "arrow_circle",
        Some('>') => "arrow_point",
        _ => "",
    }
    .to_string()
}

fn edge_start(s: &str) -> String {
    match s.trim().chars().next() {
        Some('x') => "arrow_cross",
        Some('o') => "arrow_circle",
        Some('<') => "arrow_point",
        _ => "arrow_open",
    }
    .to_string()
}

struct Parser<'a> {
    lexer: Lexer<'a>,
    /// `generateId`'s counter.
    ids: usize,
    hierarchy: Option<Vec<V>>,
}

impl Parser<'_> {
    /// `generateId`: `id-<random>-<count>`. Mermaid draws the middle part
    /// from `Math.random`; a fixed pseudo-random one keeps renders stable.
    fn generate_id(&mut self) -> String {
        self.ids += 1;
        let mut x = (self.ids as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5DEE_CE66_D1CE_5EED;
        let mut s = String::new();
        for _ in 0..12 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let d = (x % 36) as u32;
            s.push(char::from_digit(d, 36).unwrap_or('0'));
        }
        format!("id-{s}-{}", self.ids)
    }
}

impl Grammar for Parser<'_> {
    type Value = V;

    fn lex(&mut self) -> std::result::Result<Token, usize> {
        self.lexer.lex()
    }

    fn token_value(&mut self, token: &Token) -> V {
        V::Str(token.text.clone())
    }

    fn reduce(&mut self, prod: usize, rhs: Vec<V>) -> std::result::Result<V, String> {
        let mut rhs = rhs;
        let mut take = |n: usize| std::mem::take(&mut rhs[n - 1]);
        let v = match prod {
            7 => {
                self.hierarchy = Some(take(2).list());
                V::None
            }
            12 => match take(1) {
                V::List(l) => V::List(l),
                v => V::List(vec![v]),
            },
            13 => {
                let mut out = vec![take(1)];
                out.extend(take(2).list());
                V::List(out)
            }
            14 => V::Link(take(1).s(), String::new()),
            15 => V::Link(take(4).s(), take(3).s()),
            18 => {
                let width = parse_int(&take(1).s());
                let id = self.generate_id();
                V::Obj(Box::new(Rec {
                    id: Some(id),
                    kind: Some("space".into()),
                    label: Some(String::new()),
                    width: Some(width),
                    children: Some(Vec::new()),
                    ..Rec::default()
                }))
            }
            23 => {
                let (a, chain) = match take(1) {
                    V::Obj(r) => (*r, None),
                    V::List(l) => (Rec::default(), Some(l)),
                    _ => (Rec::default(), None),
                };
                let (edge_type, label) = match take(2) {
                    V::Link(t, l) => (t, l),
                    _ => (String::new(), String::new()),
                };
                let b = take(3).rec();
                let a_id = a.id.clone().unwrap_or_else(|| "undefined".into());
                let b_id = b.id.clone().unwrap_or_else(|| "undefined".into());
                V::List(vec![
                    V::Obj(Box::new(Rec {
                        id: a.id.clone(),
                        label: a.label.clone(),
                        kind: a.kind.clone(),
                        directions: a.directions.clone(),
                        chain,
                        ..Rec::default()
                    })),
                    V::Obj(Box::new(Rec {
                        id: Some(format!("{a_id}-{b_id}")),
                        start: Some(a_id),
                        end: Some(b_id),
                        label: Some(label),
                        kind: Some("edge".into()),
                        thickness: if edge_type.contains("==") {
                            "thick"
                        } else {
                            "normal"
                        }
                        .into(),
                        pattern: if edge_type.contains(".-") {
                            "dotted"
                        } else {
                            "solid"
                        }
                        .into(),
                        directions: b.directions.clone(),
                        arrow_end: edge_end(&edge_type),
                        arrow_start: edge_start(&edge_type),
                        ..Rec::default()
                    })),
                    V::Obj(Box::new(Rec {
                        id: b.id.clone(),
                        label: b.label.clone(),
                        kind: Some(type_str_to_type(b.type_str.as_deref())),
                        directions: b.directions,
                        ..Rec::default()
                    })),
                ])
            }
            24 | 25 => {
                let size = if prod == 24 {
                    parse_int(&take(2).s())
                } else {
                    1.0
                };
                let n = take(1).rec();
                V::Obj(Box::new(Rec {
                    id: n.id,
                    label: n.label,
                    kind: Some(type_str_to_type(n.type_str.as_deref())),
                    directions: n.directions,
                    width_in_columns: Some(size),
                    ..Rec::default()
                }))
            }
            26 => V::Obj(Box::new(Rec {
                kind: Some("column-setting".into()),
                columns: Some(parse_int(&take(1).s())),
                ..Rec::default()
            })),
            27 => {
                self.generate_id();
                let mut r = take(2).rec();
                r.kind = Some("composite".into());
                r.children = Some(take(3).list());
                V::Obj(Box::new(r))
            }
            28 => {
                let id = self.generate_id();
                V::Obj(Box::new(Rec {
                    id: Some(id),
                    kind: Some("composite".into()),
                    label: Some(String::new()),
                    children: Some(take(2).list()),
                    ..Rec::default()
                }))
            }
            29 => V::Obj(Box::new(Rec {
                id: Some(take(1).s()),
                ..Rec::default()
            })),
            30 => {
                let shape = take(2).rec();
                V::Obj(Box::new(Rec {
                    id: Some(take(1).s()),
                    label: shape.label,
                    type_str: shape.type_str,
                    directions: shape.directions,
                    ..Rec::default()
                }))
            }
            31 => V::List(vec![take(1)]),
            32 => {
                let mut out = vec![take(1)];
                out.extend(take(2).list());
                V::List(out)
            }
            33 => V::Obj(Box::new(Rec {
                type_str: Some(format!("{}{}", take(1).s(), take(3).s())),
                label: Some(take(2).s()),
                ..Rec::default()
            })),
            34 => {
                let dirs = take(3)
                    .list()
                    .into_iter()
                    .map(|d| d.s())
                    .collect::<Vec<_>>();
                V::Obj(Box::new(Rec {
                    type_str: Some(format!("{}{}", take(1).s(), take(4).s())),
                    label: Some(take(2).s()),
                    directions: Some(dirs),
                    ..Rec::default()
                }))
            }
            35 | 36 => V::Obj(Box::new(Rec {
                kind: Some("classDef".into()),
                id: Some(js_trim(&take(2).s()).to_string()),
                css: js_trim(&take(3).s()).to_string(),
                ..Rec::default()
            })),
            37 => V::Obj(Box::new(Rec {
                kind: Some("applyClass".into()),
                id: Some(js_trim(&take(2).s()).to_string()),
                style_class: js_trim(&take(3).s()).to_string(),
                ..Rec::default()
            })),
            38 => V::Obj(Box::new(Rec {
                kind: Some("applyStyles".into()),
                id: Some(js_trim(&take(2).s()).to_string()),
                styles_str: js_trim(&take(3).s()).to_string(),
                ..Rec::default()
            })),
            _ => rhs.into_iter().next().unwrap_or_default(),
        };
        Ok(v)
    }
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

// ---------------------------------------------------------------------------
// BlockDB

struct Db {
    nodes: Vec<Node>,
    map: HashMap<String, usize>,
    edges: Vec<Edge>,
    edge_count: HashMap<String, usize>,
    classes: Vec<ClassDef>,
    next_color: usize,
    config: DiagramConfig,
}

impl Db {
    fn new(config: DiagramConfig) -> Self {
        let root = Node {
            id: "root".into(),
            kind: "composite".into(),
            columns: Some(-1.0),
            registered: true,
            ..Node::default()
        };
        let mut map = HashMap::new();
        map.insert("root".to_string(), 0);
        Db {
            nodes: vec![root],
            map,
            edges: Vec::new(),
            edge_count: HashMap::new(),
            classes: Vec::new(),
            next_color: 0,
            config,
        }
    }

    fn set(&mut self, id: &str, idx: usize) {
        if let Some(&old) = self.map.get(id) {
            if old != idx {
                self.nodes[old].registered = false;
            }
        }
        self.map.insert(id.to_string(), idx);
        self.nodes[idx].registered = true;
    }

    fn add_style_class(&mut self, id: &str, attrs: &str) {
        let i = match self.classes.iter().position(|c| c.id == id) {
            Some(i) => i,
            None => {
                self.classes.push(ClassDef {
                    id: id.to_string(),
                    styles: Vec::new(),
                    text_styles: Vec::new(),
                });
                self.classes.len() - 1
            }
        };
        for attrib in attrs.split(',') {
            // `attrib.replace(/([^;]*);/, '$1').trim()`
            let fixed = match attrib.find(';') {
                Some(p) => format!("{}{}", &attrib[..p], &attrib[p + 1..]),
                None => attrib.to_string(),
            };
            let fixed = js_trim(&fixed).to_string();
            if attrib.contains("color") {
                let s1 = fixed.replacen("fill", "bgFill", 1);
                let s2 = s1.replacen("color", "fill", 1);
                self.classes[i].text_styles.push(s2);
            }
            self.classes[i].styles.push(fixed);
        }
    }

    fn set_css_class(&mut self, ids: &str, class: &str) {
        for id in ids.split(',') {
            let idx = match self.map.get(id) {
                Some(&i) => i,
                None => {
                    let trimmed = js_trim(id).to_string();
                    self.nodes.push(Node {
                        id: trimmed.clone(),
                        kind: "na".into(),
                        ..Node::default()
                    });
                    let i = self.nodes.len() - 1;
                    self.set(&trimmed, i);
                    i
                }
            };
            self.nodes[idx].classes.push(class.to_string());
        }
    }

    fn populate(&mut self, list: Vec<V>, parent: usize) -> std::result::Result<(), String> {
        let mut flat = Vec::new();
        for v in list {
            match v {
                V::List(l) => flat.extend(l),
                v => flat.push(v),
            }
        }
        let mut children = Vec::new();
        for v in flat {
            let mut block = match v {
                V::Obj(r) => *r,
                _ => continue,
            };
            if let Some(l) = block.label.as_mut() {
                if !l.is_empty() {
                    *l = crate::purify::sanitize(l);
                }
            }
            let kind = block.kind.clone().unwrap_or_default();
            let id = block.id.clone().unwrap_or_else(|| "undefined".into());
            match kind.as_str() {
                "classDef" => {
                    self.add_style_class(&id, &block.css);
                    continue;
                }
                "applyClass" => {
                    self.set_css_class(&id, &block.style_class);
                    continue;
                }
                "applyStyles" => {
                    if !block.styles_str.is_empty() {
                        let Some(&i) = self.map.get(&id) else {
                            return Err(format!("Cannot set properties of undefined (block {id})"));
                        };
                        self.nodes[i].styles =
                            Some(block.styles_str.split(',').map(str::to_string).collect());
                    }
                    continue;
                }
                "column-setting" => {
                    self.nodes[parent].columns = Some(block.columns.unwrap_or(-1.0));
                    continue;
                }
                "edge" => {
                    let count = self.edge_count.get(&id).copied().unwrap_or(0) + 1;
                    self.edge_count.insert(id.clone(), count);
                    let label = block.label.clone().filter(|l| !l.is_empty());
                    self.edges.push(Edge {
                        id: format!("{count}-{id}"),
                        from: block.start.clone().unwrap_or_default(),
                        to: block.end.clone().unwrap_or_default(),
                        label,
                        arrow_end: block.arrow_end.clone(),
                        arrow_start: block.arrow_start.clone(),
                        thickness: block.thickness.clone(),
                        pattern: block.pattern.clone(),
                    });
                    continue;
                }
                _ => {}
            }
            if block.label.as_deref().is_none_or(str::is_empty) {
                block.label = Some(if kind == "composite" {
                    String::new()
                } else {
                    id.clone()
                });
            }
            let label = block.label.clone().unwrap_or_default();
            let existing = self.map.get(&id).copied();
            let node = Node {
                id: id.clone(),
                label: label.clone(),
                kind: kind.clone(),
                children: Vec::new(),
                columns: block.columns,
                width_in_columns: block.width_in_columns,
                directions: block.directions.clone(),
                classes: Vec::new(),
                styles: None,
                color_index: None,
                registered: false,
            };
            self.nodes.push(node);
            let idx = self.nodes.len() - 1;
            match existing {
                None => {
                    if kind == "composite" {
                        self.nodes[idx].color_index = Some(self.next_color);
                        self.next_color += 1;
                    }
                    self.set(&id, idx);
                }
                Some(e) => {
                    if kind != "na" {
                        self.nodes[e].kind = kind.clone();
                    }
                    if label != id {
                        self.nodes[e].label = label.clone();
                    }
                }
            }
            if let Some(ch) = block.children.take() {
                self.populate(ch, idx)?;
            }
            if kind == "space" {
                let w = block.width.unwrap_or(1.0);
                // Mermaid loops `width` times; keep absurd counts bounded.
                let w = if w.is_finite() { w.min(10_000.0) } else { 0.0 };
                let mut j = 0.0;
                while j < w {
                    let mut clone = self.nodes[idx].clone();
                    clone.id = format!("{id}-{j}");
                    clone.registered = false;
                    self.nodes.push(clone);
                    let ci = self.nodes.len() - 1;
                    let cid = self.nodes[ci].id.clone();
                    self.set(&cid, ci);
                    children.push(ci);
                    j += 1.0;
                }
            } else if existing.is_none() {
                children.push(idx);
            }
        }
        self.nodes[parent].children = children;
        Ok(())
    }

    /// `calculateBlockPosition` throws on a zero or fractional column count.
    fn check_columns(&self) -> std::result::Result<(), String> {
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if !n.children.is_empty() {
                let c = n.columns.unwrap_or(-1.0);
                if c == 0.0 || c.fract() != 0.0 || c.is_nan() {
                    return Err("Columns must be an integer !== 0.".into());
                }
            }
            stack.extend(n.children.iter().copied());
        }
        Ok(())
    }
}
