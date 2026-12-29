//! The JSON diagram lexer: `packages/diagram-json/src/parser/lexer.ts` and `tokens.ts`, with
//! the helpers of `packages/core/src/parser-kit/json-fold.ts` it uses (`quotedStringEnd`,
//! `foldPathEnd`, `isJsonWordChar`). The source is lexed as written, by bytes: every rule
//! reads ASCII, so every token ends on a char boundary. Trivia (`%%` comments, directives) is
//! dropped here, as the parser's cursor skips it.

use std::collections::HashMap;
use std::ops::Range;

/// The token kinds (`T` and the shared ones the lexer writes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum T {
    Header,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Colon,
    Comma,
    Str,
    Num,
    True,
    False,
    Null,
    Direction,
    DirectionValue,
    ClassDef,
    Class,
    Style,
    ClassNames,
    Paths,
    Path,
    ClassName,
    Styles,
    FoldPath,
    FoldData,
    AccTitle,
    AccDescr,
    Newline,
    Error,
    Eof,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Token {
    pub kind: T,
    pub start: usize,
    pub end: usize,
}

/// `WORDS`.
fn word_kind(w: &[u8]) -> Option<T> {
    Some(match w {
        b"json" | b"json-beta" => T::Header,
        b"true" => T::True,
        b"false" => T::False,
        b"null" => T::Null,
        b"direction" => T::Direction,
        b"TB" | b"TD" | b"BT" | b"LR" | b"RL" => T::DirectionValue,
        b"classDef" => T::ClassDef,
        b"class" => T::Class,
        b"style" => T::Style,
        b"accTitle" => T::AccTitle,
        b"accDescr" => T::AccDescr,
        _ => return None,
    })
}

/// `StatementMode` (only a YAML diagram's statements enter `Direction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Direction,
    ClassDef,
    Class,
    Style,
    Styles,
    ClassName,
    Fold,
    FoldEnd,
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

fn is_letter(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

/// `isJsonWordChar`.
fn is_word_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

/// `isPathChar`.
fn is_path_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$' | b'.' | b'[' | b']')
}

/// `isJsonSpace`.
fn is_json_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

/// `isNumberChar`.
fn is_number_char(c: u8) -> bool {
    c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'E' | b'e')
}

/// `isGap`.
fn is_gap(c: u8) -> bool {
    is_blank(c) || c == b'\n' || c == b'\r'
}

fn scan_while(b: &[u8], mut i: usize, f: impl Fn(u8) -> bool) -> usize {
    while i < b.len() && f(b[i]) {
        i += 1;
    }
    i
}

/// `lineEnd`.
fn line_end(b: &[u8], at: usize) -> usize {
    scan_while(b, at, |c| c != b'\n' && c != b'\r')
}

/// `newlineAt`.
fn newline_at(b: &[u8], at: usize) -> usize {
    match b.get(at) {
        Some(b'\n') => 1,
        Some(b'\r') => {
            if b.get(at + 1) == Some(&b'\n') {
                2
            } else {
                1
            }
        }
        _ => 0,
    }
}

/// `quotedStringEnd`: after the closing quote of the string at `i`, or the end of its line.
fn quoted_string_end(b: &[u8], i: usize) -> usize {
    let stop = line_end(b, i);
    let mut j = i + 1;
    while j < stop {
        if b[j] == b'"' {
            return j + 1;
        }
        j += if b[j] == b'\\' { 2 } else { 1 };
    }
    stop
}

/// `foldPathEnd`: where the path at `i` ends when `@{` follows it. A scan that finds no fold
/// marks every step it took in `failed`: a scan from one of them would take the same steps and
/// fail too, so a run of tokens with no fold after it is scanned once, not once per token.
fn fold_path_end(b: &[u8], i: usize, failed: &mut Vec<bool>) -> Option<usize> {
    if failed.get(i) == Some(&true) {
        return None;
    }
    let mut j = i;
    let mut steps = Vec::new();
    while j < b.len() {
        steps.push(j);
        let c = b[j];
        if c == b'"' {
            j = quoted_string_end(b, j);
        } else if is_path_char(c) {
            j += 1;
        } else {
            break;
        }
    }
    if j > i && b.get(j) == Some(&b'@') && b.get(j + 1) == Some(&b'{') {
        return Some(j);
    }
    if steps.len() > 1 {
        if failed.is_empty() {
            failed.resize(b.len() + 1, false);
        }
        for k in steps {
            failed[k] = true;
        }
    }
    None
}

/// The first `c` in `b[i..stop]`, or `stop`.
fn index_before(b: &[u8], c: u8, i: usize, stop: usize) -> usize {
    b[i.min(stop)..stop]
        .iter()
        .position(|&x| x == c)
        .map_or(stop, |p| i + p)
}

/// `commentOrLineEnd`.
fn comment_or_line_end(b: &[u8], i: usize) -> usize {
    let stop = line_end(b, i);
    let mut j = index_before(b, b'%', i, stop);
    while j < stop && b.get(j + 1) != Some(&b'%') {
        j = index_before(b, b'%', j + 1, stop);
    }
    j
}

/// `stylesEnd`.
fn styles_end(b: &[u8], i: usize) -> usize {
    let mut end = comment_or_line_end(b, i);
    while end > i && is_blank(b[end - 1]) {
        end -= 1;
    }
    end
}

/// `wordEnd`.
fn word_end(b: &[u8], i: usize) -> usize {
    scan_while(b, i, |c| !is_gap(c))
}

/// `pathEnd`.
fn path_end(b: &[u8], i: usize) -> usize {
    let mut j = i;
    while j < b.len() {
        let c = b[j];
        if is_gap(c) {
            break;
        }
        j = if c == b'"' {
            quoted_string_end(b, j)
        } else {
            j + 1
        };
    }
    j
}

/// `codePointEnd`, on UTF-8.
fn char_end(src: &str, i: usize) -> usize {
    src[i..].chars().next().map_or(i + 1, |c| i + c.len_utf8())
}

/// One lex (`JsonLexer`).
struct Lexer<'a> {
    src: &'a str,
    b: &'a [u8],
    depth: usize,
    statement: Option<Mode>,
    directives: HashMap<usize, usize>,
    /// The lines before a YAML body: statements only, no JSON value.
    statement_only: bool,
    out: Vec<Token>,
    /// Where a fold path scan already failed (see [`fold_path_end`]).
    no_fold: Vec<bool>,
}

impl Lexer<'_> {
    fn push(&mut self, kind: T, start: usize, end: usize) -> usize {
        self.out.push(Token { kind, start, end });
        end
    }

    /// `scan`: reads the token at `i`, returns its end.
    fn scan(&mut self, i: usize) -> usize {
        let b = self.b;
        let c = b[i];
        if self.statement.is_some() {
            return self.statement_token(i, c);
        }
        if self.depth > 0 {
            if is_json_space(c) {
                return scan_while(b, i, is_json_space);
            }
            return self.value(i, c);
        }
        if is_blank(c) {
            return scan_while(b, i, is_blank);
        }
        if let Some(end) = self.outside(i, c) {
            return end;
        }
        if let Some(end) = fold_path_end(b, i, &mut self.no_fold) {
            self.statement = Some(Mode::Fold);
            return self.push(T::FoldPath, i, end);
        }
        self.value(i, c)
    }

    fn statement_token(&mut self, i: usize, c: u8) -> usize {
        let b = self.b;
        let nl = newline_at(b, i);
        if nl > 0 {
            self.statement = None;
            return self.push(T::Newline, i, i + nl);
        }
        if is_blank(c) {
            return scan_while(b, i, is_blank);
        }
        if c == b'%' && b.get(i + 1) == Some(&b'%') {
            // A comment: trivia.
            return line_end(b, i);
        }
        match self.statement {
            Some(Mode::Direction) => {
                let end = word_end(b, i);
                let kind = word_kind(&b[i..end]).filter(|&k| k == T::DirectionValue);
                self.push(kind.unwrap_or(T::Error), i, end)
            }
            Some(Mode::FoldEnd) => self.push(T::Error, i, word_end(b, i)),
            Some(Mode::Fold) => {
                self.statement = Some(Mode::FoldEnd);
                let stop = line_end(b, i);
                let close = index_before(b, b'}', i, stop);
                self.push(T::FoldData, i, if close < stop { close + 1 } else { stop })
            }
            Some(Mode::Styles) => self.push(T::Styles, i, styles_end(b, i)),
            Some(Mode::ClassDef) => {
                self.statement = Some(Mode::Styles);
                self.push(T::ClassNames, i, word_end(b, i))
            }
            Some(Mode::Class) => {
                self.statement = Some(Mode::ClassName);
                self.push(T::Paths, i, path_end(b, i))
            }
            Some(Mode::Style) => {
                self.statement = Some(Mode::Styles);
                self.push(T::Path, i, path_end(b, i))
            }
            Some(Mode::ClassName) | None => {
                self.statement = None;
                self.push(T::ClassName, i, word_end(b, i))
            }
        }
    }

    /// `outside`: a line break, a comment or a directive.
    fn outside(&mut self, i: usize, c: u8) -> Option<usize> {
        let b = self.b;
        let nl = newline_at(b, i);
        if nl > 0 {
            return Some(self.push(T::Newline, i, i + nl));
        }
        if c != b'%' || b.get(i + 1) != Some(&b'%') {
            return None;
        }
        Some(match self.directives.get(&i) {
            Some(&end) => end.max(i + 2),
            None => line_end(b, i),
        })
    }

    fn value(&mut self, i: usize, c: u8) -> usize {
        let b = self.b;
        let punct = match c {
            b'{' => Some(T::LBrace),
            b'}' => Some(T::RBrace),
            b'[' => Some(T::LBracket),
            b']' => Some(T::RBracket),
            b':' => Some(T::Colon),
            b',' => Some(T::Comma),
            _ => None,
        };
        if c == b'"' {
            return self.push(T::Str, i, quoted_string_end(b, i));
        }
        if let Some(kind) = punct {
            match kind {
                _ if self.statement_only => {}
                T::LBrace | T::LBracket => self.depth += 1,
                T::RBrace | T::RBracket if self.depth > 0 => self.depth -= 1,
                _ => {}
            }
            return self.push(kind, i, i + 1);
        }
        if c.is_ascii_digit() || c == b'-' {
            return self.push(T::Num, i, scan_while(b, i, is_number_char));
        }
        if is_letter(c) {
            return self.word(i);
        }
        let end = char_end(self.src, i);
        self.push(T::Error, i, end)
    }

    fn word(&mut self, i: usize) -> usize {
        let b = self.b;
        let end = scan_while(b, i, is_word_char);
        let kind = word_kind(&b[i..end]).filter(|&k| !self.statement_only || k != T::Header);
        let fits =
            kind.is_some_and(|k| self.depth == 0 || matches!(k, T::True | T::False | T::Null));
        let Some(kind) = kind.filter(|_| fits) else {
            return self.push(T::Error, i, end);
        };
        if matches!(kind, T::AccTitle | T::AccDescr) {
            return self.accessibility(kind, i, end);
        }
        self.statement = match kind {
            T::Direction if self.statement_only => Some(Mode::Direction),
            T::ClassDef => Some(Mode::ClassDef),
            T::Class => Some(Mode::Class),
            T::Style => Some(Mode::Style),
            _ => None,
        };
        self.push(kind, i, end)
    }

    /// `accessibility` with `accessibilityEnd`.
    fn accessibility(&mut self, kind: T, i: usize, end: usize) -> usize {
        let b = self.b;
        let j = scan_while(b, end, is_blank);
        let stop = match b.get(j) {
            Some(b':') => Some(comment_or_line_end(b, j + 1)),
            Some(b'{') if kind == T::AccDescr => {
                let close = index_before(b, b'}', j, b.len());
                Some(if close < b.len() { close + 1 } else { close })
            }
            _ => None,
        };
        match stop {
            Some(stop) => self.push(kind, i, stop),
            None => self.push(T::Error, i, end),
        }
    }
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str, directives: &[Range<usize>], statement_only: bool) -> Self {
        Lexer {
            src,
            b: src.as_bytes(),
            depth: 0,
            statement: None,
            directives: directives.iter().map(|r| (r.start, r.end)).collect(),
            statement_only,
            out: Vec::new(),
            no_fold: Vec::new(),
        }
    }

    /// `scanToLineEnd`: the tokens from `i` to the first line break, which is read too.
    fn line(&mut self, mut i: usize) -> usize {
        while i < self.b.len() {
            let read = self.out.len();
            i = self.scan(i).max(i + 1);
            if self.out.get(read).is_some_and(|t| t.kind == T::Newline) {
                break;
            }
        }
        i
    }

    /// `scanPreambleToHeader`: to the end of the header's line. `header` is where the header
    /// starts and ends; the parser finds the text before it that is no trivia.
    fn preamble(&mut self, from: usize, header: &Range<usize>) -> usize {
        let b = self.b;
        let mut i = from;
        while i < b.len() {
            if is_blank(b[i]) {
                i = scan_while(b, i, is_blank);
                continue;
            }
            if let Some(end) = self.outside(i, b[i]) {
                i = end;
                continue;
            }
            let end = match yaml_header_end(&b[i..]) {
                Some(n) => i + n,
                None if i == header.start => header.end,
                None => {
                    let end = char_end(self.src, i);
                    i = self.push(T::Error, i, end);
                    continue;
                }
            };
            self.push(T::Header, i, end);
            return self.line(end);
        }
        i
    }

    /// `scanYamlStatementLines`: the statement lines from `from`; returns where the body starts.
    fn statement_lines(&mut self, from: usize) -> usize {
        let b = self.b;
        let mut line_start = from;
        while line_start < b.len() {
            // `skipLinePrefix`: blanks and directives.
            let mut pos = line_start;
            let mut directive = false;
            loop {
                pos = scan_while(b, pos, is_blank);
                let Some(&end) = self.directives.get(&pos).filter(|&&end| end > pos) else {
                    break;
                };
                pos = end;
                directive = true;
            }
            if pos >= b.len() {
                return b.len();
            }
            let nl = newline_at(b, pos);
            if nl > 0 {
                line_start = self.push(T::Newline, pos, pos + nl);
                continue;
            }
            if !b[pos..].starts_with(b"%%") && !self.is_statement_start(pos) {
                return if directive { pos } else { line_start };
            }
            line_start = self.line(pos);
        }
        b.len()
    }

    /// `isYamlStatementStart`: whether the text at `i` begins a statement, not the YAML body.
    fn is_statement_start(&mut self, i: usize) -> bool {
        let b = self.b;
        if fold_path_end(b, i, &mut self.no_fold).is_some() {
            return true;
        }
        let end = scan_while(b, i, is_word_char);
        let blank = b.get(end).is_some_and(|&c| is_blank(c));
        let next = b.get(scan_while(b, end, is_blank)).copied();
        match &b[i..end] {
            b"accTitle" => next == Some(b':'),
            b"accDescr" => matches!(next, Some(b':' | b'{')),
            // `isYamlKeywordStatement`: an operand comes next, not a YAML key's `:`.
            b"direction" | b"classDef" | b"class" | b"style" => {
                end == b.len()
                    || newline_at(b, end) > 0
                    || b[end..].starts_with(b"%%")
                    || (blank && !matches!(next, Some(b':' | b'#')))
            }
            _ => false,
        }
    }
}

/// The length of the `yaml` or `yaml-beta` header `b` starts with
/// (`/yaml(?:-beta)?(?![\w-])/y`).
pub(crate) fn yaml_header_end(b: &[u8]) -> Option<usize> {
    let ends = |n: usize| !b.get(n).is_some_and(|&c| is_word_char(c));
    [&b"yaml-beta"[..], b"yaml"]
        .iter()
        .find(|h| b.starts_with(h) && ends(h.len()))
        .map(|h| h.len())
}

/// `lexYaml`: the tokens of a YAML diagram's header (at `header`) and of the statements before
/// its body, then `Eof`; and where the body starts.
pub(crate) fn lex_yaml(
    src: &str,
    from: usize,
    header: &Range<usize>,
    directives: &[Range<usize>],
) -> (Vec<Token>, usize) {
    let mut lx = Lexer::new(src, directives, true);
    let after_header = lx.preamble(from, header);
    // A second lexer reads the statements: the header's line leaves it no mode.
    lx.statement = None;
    let body = lx.statement_lines(after_header);
    lx.out.push(Token {
        kind: T::Eof,
        start: body,
        end: body,
    });
    (lx.out, body)
}

/// `lex(src, from, directives)`: the tokens of `src[from..]` without trivia, then `Eof`.
pub(crate) fn lex(src: &str, from: usize, directives: &[Range<usize>]) -> Vec<Token> {
    let mut lx = Lexer::new(src, directives, false);
    let mut i = from;
    while i < src.len() {
        let end = lx.scan(i);
        // Every rule consumes at least one byte.
        i = end.max(i + 1);
    }
    lx.out.push(Token {
        kind: T::Eof,
        start: src.len(),
        end: src.len(),
    });
    lx.out
}
