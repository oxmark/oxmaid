use super::{Dialect, Expression as Expr, Predicate, Railroad, Rule};
use crate::config::DiagramConfig;
use crate::purify::sanitize;
use crate::source::{self, Prepared};
use crate::{Error, ErrorKind, Result};

const MAX_DEPTH: usize = 128;
const PRIMITIVES: [&str; 8] = [
    "sequence",
    "choice",
    "optional",
    "oneOrMore",
    "zeroOrMore",
    "terminal",
    "nonterminal",
    "special",
];

/// Parses one of Mermaid's four Railroad diagram dialects.
pub fn parse(src: &str) -> Result<Railroad> {
    let split = source::split(src);
    let config =
        DiagramConfig::from_source(split.front_matter.as_deref(), &split.directives, "railroad");
    let prepared = Prepared::new(src);
    let mut parser = Parser {
        prepared: &prepared,
        pos: 0,
        dialect: Dialect::Ir,
    };
    parser.space();
    let dialect = [Dialect::Ir, Dialect::Ebnf, Dialect::Abnf, Dialect::Peg]
        .into_iter()
        .find(|dialect| parser.keyword(dialect.header()))
        .ok_or_else(|| parser.error("expected a Railroad diagram header"))?;
    parser.dialect = dialect;
    let mut railroad = Railroad {
        dialect,
        title: config.title.as_deref().and_then(clean_text),
        config,
        ..Railroad::default()
    };
    loop {
        parser.skip()?;
        if parser.keyword("title") {
            let body = parser.line_text();
            let body = unquote(&body).map_or(body.clone(), |value| {
                if dialect == Dialect::Abnf {
                    value.to_owned()
                } else {
                    decode(value)
                }
            });
            railroad.title = clean_text(&body);
        } else if parser.keyword("accTitle") {
            parser.space();
            parser.expect(":", "expected `:` after `accTitle`")?;
            railroad.acc_title = clean_text(&parser.line_text());
        } else if parser.keyword("accDescr") {
            parser.space();
            let body = if parser.take(":") {
                parser.line_text()
            } else {
                parser.skip()?;
                parser.expect("{", "expected `:` or `{` after `accDescr`")?;
                let start = parser.pos;
                parser.advance(|c| c != '}');
                let body = parser.string(start);
                parser.expect("}", "unclosed accessibility description")?;
                body.lines()
                    .map(normalize)
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            railroad.acc_descr = clean_text(&body);
        } else {
            break;
        }
    }
    while parser.peek().is_some() {
        let name = parser.name()?;
        parser.skip()?;
        let assignment = match dialect {
            Dialect::Ir | Dialect::Abnf => parser.take("="),
            Dialect::Ebnf => parser.take("::=") || parser.take("="),
            Dialect::Peg => parser.take("<-"),
        };
        if !assignment {
            return Err(parser.error("expected a rule assignment operator"));
        }
        let definition = if dialect == Dialect::Ir {
            parser.ir(0)?
        } else {
            parser.expression(0)?
        };
        parser.skip()?;
        parser.expect(";", "expected `;` after Railroad rule")?;
        railroad.rules.push(Rule { name, definition });
        parser.skip()?;
    }
    Ok(railroad)
}

struct Parser<'a> {
    prepared: &'a Prepared,
    pos: usize,
    dialect: Dialect,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.prepared.text.get(self.pos).copied()
    }

    fn advance(&mut self, predicate: impl Fn(char) -> bool) {
        self.pos += self.prepared.text[self.pos..]
            .iter()
            .take_while(|&&c| predicate(c))
            .count();
    }

    fn matches(&self, token: &str) -> bool {
        self.prepared.text[self.pos..]
            .iter()
            .copied()
            .take(token.len())
            .eq(token.chars())
    }

    fn take(&mut self, token: &str) -> bool {
        if !self.matches(token) {
            return false;
        }
        self.pos += token.len();
        true
    }

    fn keyword(&mut self, word: &str) -> bool {
        if !self.matches(word)
            || self
                .prepared
                .text
                .get(self.pos + word.len())
                .copied()
                .is_some_and(id_char)
        {
            return false;
        }
        self.pos += word.len();
        true
    }

    fn expect(&mut self, token: &str, error: &str) -> Result<()> {
        if self.take(token) {
            Ok(())
        } else {
            Err(self.error(error))
        }
    }

    fn string(&self, start: usize) -> String {
        self.prepared.text[start..self.pos].iter().collect()
    }

    fn error(&self, text: impl Into<String>) -> Error {
        let (line, column) = self.prepared.line_col(self.pos);
        Error::new(ErrorKind::Syntax, line, column, text)
    }

    fn space(&mut self) {
        self.advance(|c| matches!(c, ' ' | '\t' | '\n' | '\r'));
    }

    fn skip(&mut self) -> Result<()> {
        loop {
            self.space();
            if self.matches("%%")
                || (self.dialect == Dialect::Peg && self.peek() == Some('#'))
                || self.abnf_comment()
            {
                self.advance(|c| c != '\n');
                continue;
            }
            let terminator =
                if matches!(self.dialect, Dialect::Ir | Dialect::Ebnf) && self.take("/*") {
                    "*/"
                } else if self.dialect == Dialect::Ebnf && self.take("(*") {
                    "*)"
                } else {
                    return Ok(());
                };
            while !self.take(terminator) {
                if self.peek().is_none() {
                    return Err(self.error("unclosed Railroad block comment"));
                }
                self.pos += 1;
            }
        }
    }

    fn abnf_comment(&self) -> bool {
        self.dialect == Dialect::Abnf
            && self.peek() == Some(';')
            && self
                .prepared
                .text
                .get(self.pos + 1)
                .is_some_and(|&c| c != '\n')
    }

    fn line_text(&mut self) -> String {
        let start = self.pos;
        while self.peek().is_some_and(|c| c != '\n') && !self.matches("%%") {
            self.pos += 1;
        }
        normalize(&self.string(start))
    }

    fn name(&mut self) -> Result<String> {
        self.skip()?;
        let start = self.pos;
        if !self
            .peek()
            .is_some_and(|c| c.is_ascii_alphabetic() || (self.dialect != Dialect::Abnf && c == '_'))
        {
            return Err(self.error("expected a Railroad rule name"));
        }
        if self.dialect == Dialect::Abnf {
            self.advance(|c| c.is_ascii_alphanumeric() || c == '-');
        } else {
            self.advance(id_char);
        }
        let name = self.string(start);
        if name == "title"
            || name == self.dialect.header()
            || (self.dialect == Dialect::Ir && PRIMITIVES.contains(&name.as_str()))
        {
            return Err(self.error(format!("`{name}` is reserved in this dialect")));
        }
        Ok(name)
    }

    fn quoted(&mut self) -> Result<String> {
        let quote = self
            .peek()
            .filter(|&c| c == '"' || (self.dialect != Dialect::Abnf && c == '\''))
            .ok_or_else(|| self.error("expected a quoted string"))?;
        self.pos += 1;
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c == quote {
                let value = self.string(start);
                self.pos += 1;
                let text = if self.dialect == Dialect::Abnf {
                    value
                } else {
                    decode(&value)
                };
                return Ok(sanitize(&text));
            }
            self.pos += 1;
            if c == '\\' && self.dialect != Dialect::Abnf {
                if self
                    .peek()
                    .map_or(true, |c| matches!(c, '\n' | '\u{2028}' | '\u{2029}'))
                {
                    break;
                }
                self.pos += 1;
            }
        }
        Err(self.error("unclosed Railroad string"))
    }

    fn check_depth(&self, depth: usize) -> Result<()> {
        if depth >= MAX_DEPTH {
            Err(self.error("Railroad expression nesting exceeds 128 levels"))
        } else {
            Ok(())
        }
    }

    fn ir(&mut self, depth: usize) -> Result<Expr> {
        self.check_depth(depth)?;
        self.skip()?;
        let primitive = PRIMITIVES
            .into_iter()
            .find(|name| self.keyword(name))
            .ok_or_else(|| self.error("expected a Railroad primitive"))?;
        self.skip()?;
        self.expect("(", "expected `(` after Railroad primitive")?;
        self.skip()?;
        let node = match primitive {
            "sequence" | "choice" => {
                let mut items = vec![self.ir(depth + 1)?];
                self.skip()?;
                while self.take(",") {
                    items.push(self.ir(depth + 1)?);
                    self.skip()?;
                }
                collapse(
                    items,
                    if primitive == "sequence" {
                        Expr::Sequence
                    } else {
                        Expr::Choice
                    },
                )
            }
            "optional" => Expr::Optional(Box::new(self.ir(depth + 1)?)),
            "oneOrMore" | "zeroOrMore" => repeat(
                self.ir(depth + 1)?,
                u64::from(primitive == "oneOrMore"),
                None,
            ),
            "terminal" => Expr::Terminal(self.quoted()?),
            "nonterminal" => Expr::NonTerminal(self.quoted()?),
            _ => Expr::Special(self.quoted()?),
        };
        self.skip()?;
        self.expect(")", "expected `)` after Railroad primitive arguments")?;
        Ok(node)
    }

    fn expression(&mut self, depth: usize) -> Result<Expr> {
        self.check_depth(depth)?;
        let separator = if self.dialect == Dialect::Ebnf {
            "|"
        } else {
            "/"
        };
        let mut alternatives = vec![self.sequence(depth)?];
        while self.take(separator) {
            alternatives.push(self.sequence(depth)?);
        }
        Ok(collapse(alternatives, Expr::Choice))
    }

    fn sequence(&mut self, depth: usize) -> Result<Expr> {
        let mut terms = vec![self.term(depth)?];
        self.skip()?;
        while self.dialect == Dialect::Ebnf && self.take(",") || self.starts_term() {
            terms.push(self.term(depth)?);
            self.skip()?;
        }
        Ok(collapse(terms, Expr::Sequence))
    }

    fn starts_term(&self) -> bool {
        self.peek().is_some_and(|c| {
            c.is_ascii_alphabetic()
                || matches!(c, '(' | '"')
                || match self.dialect {
                    Dialect::Ebnf => {
                        matches!(c, '[' | '{' | '_' | '\'')
                            || (c == '?' && self.special_end().is_some())
                    }
                    Dialect::Abnf => matches!(c, '[' | '*' | '%' | '0'..='9'),
                    Dialect::Peg => matches!(c, '.' | '&' | '!' | '_' | '\''),
                    Dialect::Ir => false,
                }
        })
    }

    fn term(&mut self, depth: usize) -> Result<Expr> {
        self.skip()?;
        let predicate = if self.dialect == Dialect::Peg {
            if self.take("&") {
                Some(Predicate::And)
            } else if self.take("!") {
                Some(Predicate::Not)
            } else {
                None
            }
        } else {
            None
        };
        let bounds = if self.dialect == Dialect::Abnf
            && self.peek().is_some_and(|c| c.is_ascii_digit() || c == '*')
        {
            let first = self.integer()?;
            if self.take("*") {
                Some((first.unwrap_or(0), self.integer()?))
            } else {
                let n = first.unwrap_or(0);
                Some((n, Some(n)))
            }
        } else {
            None
        };
        let mut node = self.primary(depth)?;
        if let Some((min, max)) = bounds {
            return Ok(repeat(node, min, max));
        }
        if self.dialect == Dialect::Abnf {
            return Ok(node);
        }
        let mut depth = depth;
        loop {
            self.skip()?;
            if self.dialect == Dialect::Ebnf && self.special_end().is_some() {
                break;
            }
            node = if self.take("?") {
                Expr::Optional(Box::new(node))
            } else if self.take("*") {
                repeat(node, 0, None)
            } else if self.take("+") {
                repeat(node, 1, None)
            } else if self.dialect == Dialect::Ebnf && self.take("-") {
                let excluded = self.primary(depth + 1)?;
                Expr::Exception {
                    included: Box::new(node),
                    excluded: Box::new(excluded),
                }
            } else {
                break;
            };
            depth += 1;
            self.check_depth(depth)?;
            if self.dialect == Dialect::Peg {
                break;
            }
        }
        if let Some(predicate) = predicate {
            node = Expr::Lookahead {
                predicate,
                element: Box::new(node),
            };
        }
        Ok(node)
    }

    fn primary(&mut self, depth: usize) -> Result<Expr> {
        self.check_depth(depth)?;
        self.skip()?;
        if self
            .peek()
            .is_some_and(|c| c == '"' || (self.dialect != Dialect::Abnf && c == '\''))
        {
            return self.quoted().map(Expr::Terminal);
        }
        if self.take("(") {
            let node = self.expression(depth + 1)?;
            self.expect(")", "expected `)` after group")?;
            return Ok(node);
        }
        if self.dialect != Dialect::Peg && self.take("[") {
            let node = self.expression(depth + 1)?;
            self.expect("]", "expected `]` after optional group")?;
            return Ok(Expr::Optional(Box::new(node)));
        }
        if self.dialect == Dialect::Ebnf {
            if self.take("{") {
                let node = self.expression(depth + 1)?;
                self.expect("}", "expected `}` after repeated group")?;
                return Ok(repeat(node, 0, None));
            }
            if let Some(end) = self.special_end() {
                self.pos += 1;
                let start = self.pos;
                self.pos = end;
                let text = sanitize(self.string(start).trim());
                self.pos += 1;
                return Ok(Expr::Special(text));
            }
        } else if self.dialect == Dialect::Abnf && self.peek() == Some('%') {
            return self.numeric().map(Expr::Numeric);
        } else if self.dialect == Dialect::Peg && self.take(".") {
            return Ok(Expr::Any);
        }
        self.name().map(Expr::NonTerminal)
    }

    fn integer(&mut self) -> Result<Option<u64>> {
        let start = self.pos;
        self.advance(|c| c.is_ascii_digit());
        if start == self.pos {
            Ok(None)
        } else {
            self.string(start)
                .parse()
                .map(Some)
                .map_err(|_| self.error("ABNF repetition count is too large"))
        }
    }

    fn numeric(&mut self) -> Result<String> {
        let start = self.pos;
        self.pos += 1;
        if !self
            .peek()
            .is_some_and(|c| matches!(c, 'x' | 'X' | 'd' | 'D' | 'b' | 'B'))
        {
            return Err(self.error("expected an ABNF numeric base `%x`, `%d`, or `%b`"));
        }
        self.pos += 1;
        loop {
            let begin = self.pos;
            self.advance(|c| c.is_ascii_hexdigit());
            if begin == self.pos {
                return Err(self.error("expected a numeric value"));
            }
            if !matches!(self.peek(), Some('.' | '-')) {
                break;
            }
            self.pos += 1;
        }
        Ok(self.string(start))
    }

    fn special_end(&self) -> Option<usize> {
        if self.peek() != Some('?') {
            return None;
        }
        let mut has_text = false;
        for (i, &c) in self.prepared.text[self.pos + 1..].iter().enumerate() {
            if c == ';' {
                break;
            }
            if c == '?' {
                return has_text.then_some(self.pos + 1 + i);
            }
            has_text |= !c.is_whitespace();
        }
        None
    }
}

fn id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}
fn clean_text(text: &str) -> Option<String> {
    let value = sanitize(text);
    (!value.is_empty()).then_some(value)
}
fn normalize(text: &str) -> String {
    let mut out = String::new();
    let mut spaces = None;
    for c in text.trim().chars() {
        if matches!(c, ' ' | '\t') {
            spaces = Some(if spaces.is_some() { ' ' } else { c });
        } else {
            out.extend(spaces.take());
            out.push(c);
        }
    }
    out
}
fn unquote(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|&c| c == '"' || c == '\'')?;
    text.strip_prefix(quote)?.strip_suffix(quote)
}
fn decode(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next() {
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some(c) => c,
            None => '\\',
        });
    }
    out
}
fn collapse(mut items: Vec<Expr>, variant: fn(Vec<Expr>) -> Expr) -> Expr {
    if items.len() == 1 {
        items.pop().unwrap()
    } else {
        variant(items)
    }
}
fn repeat(element: Expr, min: u64, max: Option<u64>) -> Expr {
    if min == 0 && max == Some(1) {
        Expr::Optional(Box::new(element))
    } else {
        Expr::Repetition {
            element: Box::new(element),
            min,
            max,
        }
    }
}
