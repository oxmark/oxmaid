//! `shared/src/parser/flow-lexer.ts` (with what it uses of `state-lexer.ts`): the flow family's
//! lexer, a state machine mirroring the start conditions of v12's `flow.jison`. A dialect
//! ([`LexDialect`]) gives its keyword table, its character classes and the rules that differ:
//! links and edge text, blanks, and what it reads inside a label.
//!
//! It lexes [`SourceView::text`] (the text v12 lexed, CRs kept, plus the line break v12
//! appended). Tokens hold offsets into that text; [`SourceView::cook`] reads them back as v12's
//! parser saw them. Trivia (comments, directives, the `click` keyword) is not written: the
//! parser skips it. Every scan is linear in the text it consumes, with the TypeScript's memos.

use super::kinds::{
    state as S, Tail, ELLIPSE_STOP, K, KEYWORD_START, LINK_ID_STOP, NODE, PUNCTUATION_START,
    SHAPE_DATA_STOP, TEXT_STOP, TRAP_STOP,
};
use crate::v13::core::parser_kit::chars::{
    cp_at, has_class, is_blank, is_digit, is_line_end, is_space, is_unicode_letter, is_word,
    space_len, NONE,
};
use crate::v13::core::parser_kit::source_view::SourceView;

/// A token: its kind and its range in the lexed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token {
    pub kind: K,
    pub start: usize,
    pub end: usize,
}

/// What a dialect gives the family's lexer (`FlowLexerDialect` and the abstract rules of
/// `FlowLexer`). Each rule is called with the lexer, once a token.
pub(crate) trait LexDialect: Sized {
    /// `flowChars(…)` of the dialect.
    fn chars() -> &'static [u8; 128];
    /// The dialect's own keywords in jison's rule order: word, kind, tail.
    fn keywords() -> &'static [(&'static str, K, Tail)];
    /// v12 trimmed the text before lexing it.
    const TRIM: bool;
    /// The INITIAL rules; a dialect may put rules of its own before the family's.
    fn initial(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool {
        lx.family_initial(c)
    }
    /// The INITIAL link rules at p (`c`: a blank or a character a link may start with).
    fn link(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool;
    /// The INITIAL rules for the blank `c` at p.
    fn blank_rule(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool;
    /// The edge text states.
    fn edge_text(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool;
    /// The dialect's own rule for `c` inside a label or the direction state.
    fn label_token(lx: &mut FlowLexer<'_, Self>, c: u32) -> Option<bool>;
    /// The end of the `<ellipseText>` run that starts before `q`.
    fn ellipse_run(lx: &mut FlowLexer<'_, Self>, q: usize) -> usize;
    /// The last INITIAL rule: an id, or a letter outside ASCII (agentflow tries a comment
    /// first).
    fn word(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool {
        lx.word(c)
    }
}

/// One lex. Offsets are into `text`, the view's text plus the appended line break.
pub(crate) struct FlowLexer<'a, D: LexDialect> {
    pub view: &'a SourceView,
    pub text: Vec<u8>,
    /// Length of v12's text without the appended line break.
    pub len: usize,
    pub n: usize,
    pub p: usize,
    pub state: u8,
    stack: Vec<u8>,
    pub first_graph: bool,
    pub tokens: Vec<Token>,
    /// The dialect's own lexer state.
    pub d: D,
    dir_next: Option<usize>,
    at_next: Option<usize>,
    line_end_at: Option<usize>,
    dir_failed: usize,
    run_end: usize,
    run_at: Option<usize>,
    pub ws_from: Option<usize>,
    pub ws_to: usize,
}

fn find_from(text: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= text.len() || needle.is_empty() {
        return None;
    }
    text[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|k| k + from)
}

impl<'a, D: LexDialect> FlowLexer<'a, D> {
    /// A lexer of `view.text` from the local offset `from`.
    pub(crate) fn new(view: &'a SourceView, from: usize, graph_keyword: bool, d: D) -> Self {
        let mut text = Vec::with_capacity(view.text.len() + 1);
        text.extend_from_slice(view.text.as_bytes());
        let len = text.len();
        text.push(b'\n');
        let n = text.len();
        let p = from.min(len);
        let dir_next = find_from(&text, b"direction", p);
        let at_next = text[p..].iter().position(|&c| c == b'@').map(|k| k + p);
        FlowLexer {
            view,
            text,
            len,
            n,
            p,
            state: S::INITIAL,
            stack: Vec::new(),
            first_graph: graph_keyword,
            tokens: Vec::with_capacity((len - p) / 4 + 8),
            d,
            dir_next,
            at_next,
            line_end_at: None,
            dir_failed: 0,
            run_end: 0,
            run_at: None,
            ws_from: None,
            ws_to: 0,
        }
    }

    /// Lex to the end.
    pub(crate) fn run(mut self) -> Vec<Token> {
        if D::TRIM && self.first_graph {
            while self.p < self.len {
                let l = space_len(&self.text, self.p);
                if l == 0 {
                    break;
                }
                self.p += l;
            }
        }
        while self.p < self.n {
            let before = self.p;
            let c = self.c(self.p);
            if !self.step(c) || self.p == before {
                self.no_match();
            }
        }
        let kind = match self.state {
            S::ACC_TITLE => Some(K::AccTitleValue),
            S::ACC_DESCR => Some(K::AccDescrValue),
            S::ACC_DESCR_MULTILINE => Some(K::AccDescrMultilineValue),
            S::CLICK => Some(K::Click),
            S::CALLBACKNAME => Some(K::CallbackName),
            S::CALLBACKARGS => Some(K::CallbackArgs),
            _ => None,
        };
        if let Some(kind) = kind {
            self.emit(kind, self.len, self.len);
        }
        if self.state == S::INITIAL {
            self.emit(K::Eof, self.len, self.len);
        }
        self.tokens
    }

    /// The character at `i` (decoded when outside ASCII), [`NONE`] past the end.
    pub(crate) fn c(&self, i: usize) -> u32 {
        match self.text.get(i) {
            Some(&b) if b < 0x80 => u32::from(b),
            Some(_) => cp_at(&self.text, i).0,
            None => NONE,
        }
    }

    /// The byte at `i`, 0 past the end.
    pub(crate) fn b(&self, i: usize) -> u8 {
        self.text.get(i).copied().unwrap_or(0)
    }

    fn no_match(&mut self) {
        let len = cp_at(&self.text, self.p).1.max(1);
        let end = (self.p + len).min(self.n);
        self.emit(K::Error, self.p, end);
        self.stack.clear();
        self.state = S::INITIAL;
    }

    /// Write the token `text[s, end)` and move to `end`.
    pub(crate) fn emit(&mut self, kind: K, s: usize, end: usize) {
        let a = s.min(self.len);
        let last = end.min(self.len);
        let b = if last > s { last } else { a };
        self.tokens.push(Token {
            kind,
            start: a,
            end: b,
        });
        self.p = end;
    }

    pub(crate) fn push_state(&mut self, state: u8) {
        self.stack.push(self.state);
        self.state = state;
    }

    pub(crate) fn pop_state(&mut self) {
        self.state = self.stack.pop().unwrap_or(S::INITIAL);
    }

    // --- Character tests and scans ----------------------------------------------------------

    /// A `"` that v12 had not turned into `'`.
    pub(crate) fn is_quote(&self, i: usize) -> bool {
        self.b(i) == b'"' && !self.view.quoted(i)
    }

    fn find(&self, ch: u8, start: usize) -> usize {
        if start >= self.n {
            return self.n;
        }
        self.text[start..]
            .iter()
            .position(|&c| c == ch)
            .map_or(self.n, |k| k + start)
    }

    fn next_quote(&self, from: usize) -> usize {
        let mut e = self.find(b'"', from);
        while e < self.n && !self.is_quote(e) {
            e = self.find(b'"', e + 1);
        }
        e
    }

    /// Whether `\s` is at `i`.
    pub(crate) fn space_at(&self, i: usize) -> bool {
        space_len(&self.text, i) > 0
    }

    /// The end of the run of blanks that starts at `q` (`blankRunEnd` + 1).
    pub(crate) fn blank_run_after(&self, q: usize) -> usize {
        let mut j = q;
        loop {
            let l = space_len(&self.text, j);
            if l == 0 || j + l > self.n {
                return j.max(q + 1);
            }
            j += l;
        }
    }

    /// jison `(\r?\n)*\s*\n`: a blank run up to its last line feed.
    fn no_dir_end(&self, q: usize) -> Option<usize> {
        let mut last = None;
        let mut j = q;
        while j < self.n {
            let l = space_len(&self.text, j);
            if l == 0 {
                break;
            }
            let ch = self.text[j];
            if ch == b'\n' || (ch == b'\r' && self.b(j + 1) != b'\n') {
                last = Some(j);
            }
            j += l;
        }
        last.map(|l| l + 1)
    }

    /// jison `(\r?\n)+`.
    pub(crate) fn newline_end(&self, q: usize) -> Option<usize> {
        let mut j = q;
        while j < self.n && matches!(self.text[j], b'\n' | b'\r') {
            j += 1;
        }
        (j > q).then_some(j)
    }

    /// `/#\w+;/y` at `q`.
    fn entity_at(&self, q: usize) -> bool {
        if self.b(q) != b'#' {
            return false;
        }
        let mut j = q + 1;
        while j < self.n && is_word(u32::from(self.text[j])) {
            j += 1;
        }
        j > q + 1 && self.b(j) == b';'
    }

    /// `word` at p, not followed by a word character.
    fn kw(&self, word: &str) -> bool {
        self.text[self.p..].starts_with(word.as_bytes()) && !is_word(self.c(self.p + word.len()))
    }

    /// First character after any run of whitespace starting at q.
    pub(crate) fn skip_ws(&mut self, q: usize) -> usize {
        if let Some(from) = self.ws_from {
            if q >= from && q <= self.ws_to {
                return self.ws_to;
            }
        }
        let mut j = q;
        if self.space_at(q) {
            while j < self.n {
                let l = space_len(&self.text, j);
                if l == 0 {
                    break;
                }
                j += l;
            }
            self.ws_from = Some(q);
            self.ws_to = j;
        }
        j
    }

    /// The end of `\s*` from `q`.
    pub(crate) fn spaces(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n {
            let l = space_len(&self.text, j);
            if l == 0 {
                break;
            }
            j += l;
        }
        j
    }

    // --- Rules shared by several states -----------------------------------------------------

    pub(crate) fn quote(&mut self) {
        if self.b(self.p + 1) == b'`' {
            self.push_state(S::MD_STRING);
            self.p += 2;
        } else {
            self.push_state(S::STRING);
            self.p += 1;
        }
    }

    /// The shape openers; `c` is `(`, `[`, `|` or `{`.
    pub(crate) fn opener(&mut self, c: u32) -> bool {
        match c {
            0x28 => self.paren_opener(self.b(self.p + 1)),
            0x5b => self.bracket_opener(self.b(self.p + 1)),
            0x7c => self.open(S::TEXT, K::Pipe, 1),
            0x7b => self.open(S::TEXT, K::DiamondStart, 1),
            _ => false,
        }
    }

    fn paren_opener(&mut self, d: u8) -> bool {
        match d {
            b'-' => self.open(S::ELLIPSE_TEXT, K::EllipseStart, 2),
            b'[' => self.open(S::TEXT, K::StadiumStart, 2),
            b'(' if self.b(self.p + 2) == b'(' => self.open(S::TEXT, K::DoubleCircleStart, 3),
            _ => self.open(S::TEXT, K::PS, 1),
        }
    }

    fn bracket_opener(&mut self, d: u8) -> bool {
        match d {
            b'[' => self.open(S::TEXT, K::SubroutineStart, 2),
            b'(' => self.open(S::TEXT, K::CylinderStart, 2),
            b'/' => self.open(S::TRAP_TEXT, K::TrapStart, 2),
            b'\\' => self.open(S::TRAP_TEXT, K::InvTrapStart, 2),
            _ => self.open(S::TEXT, K::Sqs, 1),
        }
    }

    fn open(&mut self, state: u8, kind: K, length: usize) -> bool {
        self.push_state(state);
        self.token(kind, length)
    }

    /// A token of `length` bytes at p.
    pub(crate) fn token(&mut self, kind: K, length: usize) -> bool {
        self.emit(kind, self.p, self.p + length);
        true
    }

    /// A header keyword of `length` bytes at p; the first opens the direction state.
    pub(crate) fn graph(&mut self, length: usize) -> bool {
        if self.first_graph {
            self.first_graph = false;
            self.push_state(S::DIR);
        }
        self.token(K::Graph, length)
    }

    pub(crate) fn node_string(&mut self) -> bool {
        let chars = D::chars();
        let p = self.p;
        let mut q = p;
        while q < self.n {
            let ch = self.text[q];
            if ch == b'#' && self.entity_at(q) {
                break;
            }
            if has_class(chars, u32::from(ch), NODE) {
                q += 1;
            } else if ch == b'-' && q + 1 < self.n {
                let d = self.text[q + 1];
                if d == b'>' || d == b'-' || d == b'.' {
                    break;
                }
                q += 1;
            } else {
                break;
            }
        }
        if q == p {
            return false;
        }
        self.emit(K::NodeString, p, q);
        true
    }

    fn is_run_break(&self, q: usize) -> bool {
        let ch = self.c(q);
        if has_class(D::chars(), ch, LINK_ID_STOP) {
            return true;
        }
        (ch == 0x22 && self.is_quote(q)) || is_space(ch)
    }

    // --- States -----------------------------------------------------------------------------

    fn step(&mut self, c: u32) -> bool {
        match self.state {
            S::INITIAL => D::initial(self, c),
            S::STRING => self.string(c),
            S::MD_STRING => self.md_string(c),
            S::ACC_TITLE | S::ACC_DESCR => self.acc_value(),
            S::ACC_DESCR_MULTILINE => self.acc_descr_multiline(c),
            S::DIR => self.dir(c),
            S::TEXT => self.text_state(c),
            S::ELLIPSE_TEXT => self.ellipse_text(c),
            S::TRAP_TEXT => self.trap_text(c),
            S::EDGE_TEXT | S::THICK_EDGE_TEXT | S::DOTTED_EDGE_TEXT => D::edge_text(self, c),
            S::CLICK => self.click(c),
            S::CALLBACKNAME => self.callback_name(c),
            S::CALLBACKARGS => self.callback_args(c),
            S::SHAPE_DATA => self.shape_data(c),
            S::SHAPE_DATA_STR => self.shape_data_str(c),
            _ => false,
        }
    }

    /// The INITIAL rules, in jison's order.
    pub(crate) fn family_initial(&mut self, c: u32) -> bool {
        let r = if c > 127 { 0 } else { D::chars()[c as usize] };
        if r & KEYWORD_START != 0 && self.keyword(c) {
            return true;
        }
        if self.direction() || self.link_id(c) {
            return true;
        }
        if r & PUNCTUATION_START != 0 && self.punctuation(c) {
            return true;
        }
        ((c > 127 || is_space(c)) && D::blank_rule(self, c)) || D::word(self, c)
    }

    fn keyword(&mut self, c: u32) -> bool {
        match c {
            0x61 => self.acc_keyword() || self.own_keyword(c),
            0x40 => self.shape_data_start(),
            0x63 => self.c_keyword() || self.own_keyword(c),
            0x22 => self.quote_start(),
            0x68 => self.href(),
            0x5f => self.link_target(),
            _ => self.own_keyword(c),
        }
    }

    fn shape_data_start(&mut self) -> bool {
        if self.b(self.p + 1) != b'{' {
            return false;
        }
        self.push_state(S::SHAPE_DATA);
        self.token(K::ShapeData, 2)
    }

    fn quote_start(&mut self) -> bool {
        if !self.is_quote(self.p) {
            return false;
        }
        self.quote();
        true
    }

    fn href(&mut self) -> bool {
        let p = self.p;
        if !self.text[p..].starts_with(b"href") || !is_space(self.c(p + 4)) {
            return false;
        }
        let crlf = self.b(p + 4) == b'\r' && self.b(p + 5) == b'\n';
        let l = if crlf {
            2
        } else {
            space_len(&self.text, p + 4)
        };
        self.emit(K::Href, p, p + 4 + l);
        true
    }

    fn link_target(&mut self) -> bool {
        for target in ["_self", "_blank", "_parent", "_top"] {
            if self.kw(target) {
                return self.token(K::LinkTarget, target.len());
            }
        }
        false
    }

    /// `accTitle\s*:\s*`, `accDescr\s*:\s*` and `accDescr\s*\{\s*`.
    fn acc_keyword(&mut self) -> bool {
        let p = self.p;
        if !self.text[p..].starts_with(b"acc") {
            return false;
        }
        if self.text[p..].starts_with(b"accTitle") {
            let e = self.spaces(p + 8);
            if self.b(e) == b':' {
                let e = self.spaces(e + 1);
                self.push_state(S::ACC_TITLE);
                self.emit(K::AccTitle, p, e);
                return true;
            }
        }
        if self.text[p..].starts_with(b"accDescr") {
            let e = self.spaces(p + 8);
            if self.b(e) == b':' {
                let e = self.spaces(e + 1);
                self.push_state(S::ACC_DESCR);
                self.emit(K::AccDescr, p, e);
                return true;
            }
            if self.b(e) == b'{' {
                let e = self.spaces(e + 1);
                self.push_state(S::ACC_DESCR_MULTILINE);
                self.p = e;
                return true;
            }
        }
        false
    }

    /// `call\s+`, `classDef`, `class` and `click\s+`, in jison's order.
    fn c_keyword(&mut self) -> bool {
        let p = self.p;
        if self.text[p..].starts_with(b"call") && self.space_at(p + 4) {
            let e = self.spaces(p + 4);
            self.push_state(S::CALLBACKNAME);
            self.p = e;
            return true;
        }
        if self.kw("classDef") {
            return self.token(K::ClassDef, 8);
        }
        if self.kw("class") {
            return self.token(K::Class, 5);
        }
        if self.text[p..].starts_with(b"click") && self.space_at(p + 5) {
            let e = self.spaces(p + 5);
            self.push_state(S::CLICK);
            // The keyword is trivia to the parser: no token.
            self.p = e;
            return true;
        }
        false
    }

    fn own_keyword(&mut self, c: u32) -> bool {
        if c > 127 {
            return false;
        }
        for &(word, kind, tail) in D::keywords() {
            if word.as_bytes()[0] as u32 != c || !self.kw(word) {
                continue;
            }
            if tail == Tail::Graph {
                return self.graph(word.len());
            }
            let mut e = self.p + word.len();
            match tail {
                Tail::Blanks => {
                    while is_blank(self.c(e)) {
                        e += 1;
                    }
                }
                Tail::Spaces => e = self.spaces(e),
                _ => {}
            }
            self.emit(kind, self.p, e);
            return true;
        }
        false
    }

    /// `.*direction\s+XX[^\n\r]*`, tried only on lines that hold `direction`.
    fn direction(&mut self) -> bool {
        let p = self.p;
        let Some(mut next) = self.dir_next else {
            return false;
        };
        if p < self.dir_failed {
            return false;
        }
        if next < p {
            match find_from(&self.text, b"direction", p) {
                Some(k) => {
                    next = k;
                    self.dir_next = Some(k);
                }
                None => {
                    self.dir_next = None;
                    return false;
                }
            }
        }
        if self.line_end_at.is_none_or(|e| e < p) {
            let mut e = p;
            while e < self.n && !is_line_end(self.c(e)) {
                e += cp_at(&self.text, e).1.max(1);
            }
            self.line_end_at = Some(e);
        }
        let line_end = self.line_end_at.unwrap_or(p);
        if next >= line_end {
            return false;
        }
        for (i, dir) in super::kinds::FLOW_DIRECTIONS.iter().enumerate() {
            // Greedy `.*`: the last `direction` on the line that matches.
            let mut k = line_end;
            while k > p {
                k -= 1;
                if self.text[k] != b'd' || !self.text[k..].starts_with(b"direction") {
                    continue;
                }
                let s = k + 9;
                if !self.space_at(s) {
                    continue;
                }
                let t = self.spaces(s);
                if !self.text[t..].starts_with(dir.as_bytes()) {
                    continue;
                }
                let mut e = t + 2;
                while e < self.n && !matches!(self.text[e], b'\n' | b'\r') {
                    e += 1;
                }
                let kind = [
                    K::DirectionTB,
                    K::DirectionBT,
                    K::DirectionRL,
                    K::DirectionLR,
                    K::DirectionTD,
                ][i];
                self.emit(kind, p, e);
                return true;
            }
        }
        self.dir_failed = line_end;
        false
    }

    /// A link id: a run of id characters up to its last `@` not followed by `{` or `"`.
    fn link_id(&mut self, _c: u32) -> bool {
        let p = self.p;
        if self.at_next.is_none() || self.is_run_break(p) {
            return false;
        }
        if p >= self.run_end {
            self.scan_run(p);
        }
        match self.run_at {
            Some(at) if at > p => {
                self.emit(K::LinkId, p, at + 1);
                true
            }
            _ => false,
        }
    }

    fn scan_run(&mut self, p: usize) {
        if self.at_next.is_some_and(|a| a < p) {
            self.at_next = self.text[p..]
                .iter()
                .position(|&c| c == b'@')
                .map(|k| k + p);
        }
        let mut q = p;
        while q < self.n && !self.is_run_break(q) {
            q += 1;
        }
        self.run_end = q;
        self.run_at = match self.at_next {
            Some(a) if a < q => self.last_link_at(q, a),
            _ => None,
        };
    }

    fn last_link_at(&self, q: usize, from: usize) -> Option<usize> {
        let mut k = q.min(self.n - 1);
        while k > from {
            k -= 1;
            if self.text[k] != b'@' {
                continue;
            }
            let after = self.b(k + 1);
            if after != b'{' && !(after == b'"' && self.is_quote(k + 1)) {
                return Some(k);
            }
        }
        None
    }

    fn punctuation(&mut self, c: u32) -> bool {
        let p = self.p;
        if is_digit(c) {
            let mut e = p + 1;
            while is_digit(self.c(e)) {
                e += 1;
            }
            self.emit(K::Num, p, e);
            return true;
        }
        match c {
            0x23 => {
                if self.entity_at(p) {
                    return false;
                }
                self.token(K::Brkt, 1)
            }
            0x3a => {
                if self.b(p + 1) == b':' && self.b(p + 2) == b':' {
                    return self.token(K::StyleSeparator, 3);
                }
                self.token(K::Colon, 1)
            }
            0x26 => self.token(K::Amp, 1),
            0x3b => self.token(K::Semi, 1),
            0x2c => self.token(K::Comma, 1),
            0x2a => self.token(K::Mult, 1),
            0x5e => self.token(K::Up, 1),
            _ => self.shape_or_link(c),
        }
    }

    fn shape_or_link(&mut self, c: u32) -> bool {
        match c {
            0x78 | 0x6f | 0x2e => D::link(self, c) || self.node_string(),
            0x3c => D::link(self, c) || self.token(K::TagStart, 1),
            0x2d => D::link(self, c) || self.node_string() || self.token(K::Minus, 1),
            0x3d | 0x7e => D::link(self, c),
            _ => self.shape(c),
        }
    }

    fn shape(&mut self, c: u32) -> bool {
        let p = self.p;
        match c {
            0x5b => {
                if self.b(p + 1) == b'|' {
                    return self.token(K::VertexWithPropsStart, 2);
                }
                self.opener(c)
            }
            0x28 | 0x7c | 0x7b => self.opener(c),
            0x3e => {
                self.push_state(S::TEXT);
                self.token(K::TagEnd, 1)
            }
            0x5c => {
                if self.b(p + 1) == b'|' {
                    return self.token(K::Sep, 2);
                }
                self.node_string()
            }
            0x76 => {
                if !is_word(self.c(p + 1)) {
                    return self.token(K::Down, 1);
                }
                self.node_string()
            }
            _ => false,
        }
    }

    /// An id, or a letter outside ASCII.
    pub(crate) fn word(&mut self, c: u32) -> bool {
        if c <= 127 {
            return self.node_string();
        }
        if !is_unicode_letter(c) {
            return false;
        }
        let l = cp_at(&self.text, self.p).1;
        self.token(K::UnicodeText, l)
    }

    fn string(&mut self, c: u32) -> bool {
        if c == 0x22 && self.is_quote(self.p) {
            if self.b(self.p + 1) == b'`' {
                self.push_state(S::MD_STRING);
                self.p += 2;
            } else {
                self.pop_state();
                self.p += 1;
            }
        } else {
            let e = self.next_quote(self.p);
            self.emit(K::Str, self.p, e);
        }
        true
    }

    fn md_string(&mut self, c: u32) -> bool {
        if c == 0x60 {
            if !self.is_quote(self.p + 1) {
                return false;
            }
            self.pop_state();
            self.p += 2;
            return true;
        }
        if c == 0x22 && self.is_quote(self.p) {
            self.quote();
            return true;
        }
        let mut q = self.p + 1;
        while q < self.n {
            let ch = self.text[q];
            if ch == b'`' || (ch == b'"' && self.is_quote(q)) {
                break;
            }
            q += 1;
        }
        self.emit(K::MdStr, self.p, q);
        true
    }

    fn acc_value(&mut self) -> bool {
        let mut e = self.p;
        while e < self.n && !matches!(self.text[e], b'\n' | b'\r') {
            e += 1;
        }
        let kind = if self.state == S::ACC_TITLE {
            K::AccTitleValue
        } else {
            K::AccDescrValue
        };
        self.pop_state();
        self.emit(kind, self.p, e);
        true
    }

    fn acc_descr_multiline(&mut self, c: u32) -> bool {
        if c == 0x7d {
            self.pop_state();
            self.p += 1;
        } else {
            let e = self.find(b'}', self.p);
            self.emit(K::AccDescrMultilineValue, self.p, e);
        }
        true
    }

    /// `\s*(?:LR|RL|TB|BT|TD|BR)\b`, `\s*[<>^]` and `\s*v\b` at `p`.
    fn dir_word(&self, p: usize) -> Option<usize> {
        let t = self.spaces(p);
        let two = self.text.get(t..t + 2);
        if matches!(two, Some(b"LR" | b"RL" | b"TB" | b"BT" | b"TD" | b"BR"))
            && !is_word(self.c(t + 2))
        {
            return Some(t + 2);
        }
        if matches!(self.b(t), b'<' | b'>' | b'^') {
            return Some(t + 1);
        }
        if self.b(t) == b'v' && !is_word(self.c(t + 1)) {
            return Some(t + 1);
        }
        None
    }

    fn dir(&mut self, c: u32) -> bool {
        let p = self.p;
        if c == 0x22 && self.is_quote(p) {
            self.quote();
        } else if let Some(e) = self.no_dir_end(p) {
            self.pop_state();
            self.emit(K::NoDir, p, e);
        } else if let Some(e) = self.dir_word(p) {
            self.pop_state();
            self.emit(K::Dir, p, e);
        } else {
            return match D::label_token(self, c) {
                Some(r) => r,
                None => self.opener(c),
            };
        }
        true
    }

    fn text_state(&mut self, c: u32) -> bool {
        let p = self.p;
        let d = self.b(p + 1);
        match c {
            0x28 | 0x5b | 0x7b => return self.opener(c),
            0x5d => {
                self.pop_state();
                return match d {
                    b')' => self.token(K::StadiumEnd, 2),
                    b']' => self.token(K::SubroutineEnd, 2),
                    _ => self.token(K::Sqe, 1),
                };
            }
            0x29 => {
                self.pop_state();
                if d == b']' {
                    return self.token(K::CylinderEnd, 2);
                }
                if d == b')' && self.b(p + 2) == b')' {
                    return self.token(K::DoubleCircleEnd, 3);
                }
                return self.token(K::PE, 1);
            }
            0x7c => {
                self.pop_state();
                return self.token(K::Pipe, 1);
            }
            0x7d => {
                self.pop_state();
                return self.token(K::DiamondStop, 1);
            }
            _ => {}
        }
        if c == 0x22 && self.is_quote(p) {
            self.quote();
            return true;
        }
        if let Some(own) = D::label_token(self, c) {
            return own;
        }
        let e = self.run_end_at(p + 1, TEXT_STOP, true);
        self.emit(K::Text, p, e);
        true
    }

    /// The end of the label run that starts before `q`.
    fn run_end_at(&self, mut q: usize, stop: u8, quotes: bool) -> usize {
        let chars = D::chars();
        while q < self.n {
            let ch = self.text[q];
            if has_class(chars, u32::from(ch), stop) {
                if ch != b'%' || self.b(q + 1) == b'%' {
                    break;
                }
            } else if quotes && ch == b'"' && self.is_quote(q) {
                break;
            }
            q += 1;
        }
        q
    }

    fn ellipse_text(&mut self, c: u32) -> bool {
        let p = self.p;
        let d = self.b(p + 1);
        if c == 0x22 && self.is_quote(p) {
            self.quote();
            return true;
        }
        if let Some(own) = D::label_token(self, c) {
            return own;
        }
        if (c == 0x2d || c == 0x2f || c == 0x29) && d == b')' {
            self.pop_state();
            return self.token(K::EllipseEnd, 2);
        }
        if c == 0x28 || c == 0x5b || c == 0x7b {
            return self.opener(c);
        }
        if c == 0x29 || c == 0x5d || c == 0x7d {
            return false;
        }
        let e = D::ellipse_run(self, p + 1);
        self.emit(K::Text, p, e);
        true
    }

    fn trap_text(&mut self, c: u32) -> bool {
        let p = self.p;
        let d = self.b(p + 1);
        if c == 0x22 && self.is_quote(p) {
            self.quote();
            return true;
        }
        if let Some(own) = D::label_token(self, c) {
            return own;
        }
        let end = d == b']';
        match c {
            0x28 => {
                if !end {
                    return self.opener(c);
                }
                self.pop_state();
                return self.token(K::TrapEnd, 2);
            }
            0x5b | 0x7b => return self.opener(c),
            0x5c => {
                if !end {
                    return self.token(K::Text, 1);
                }
                self.pop_state();
                return self.token(K::TrapEnd, 2);
            }
            0x2f => {
                if !end {
                    return self.token(K::Text, 1);
                }
                self.pop_state();
                return self.token(K::InvTrapEnd, 2);
            }
            0x5d | 0x29 => {
                if !end {
                    return false;
                }
                self.pop_state();
                return self.token(K::TrapEnd, 2);
            }
            0x7d => return false,
            _ => {}
        }
        if (c == 0x3f || c == 0x3d) && end {
            self.pop_state();
            return self.token(K::TrapEnd, 2);
        }
        let e = self.run_end_at(p + 1, TRAP_STOP, false);
        self.emit(K::Text, p, e);
        true
    }

    fn click(&mut self, c: u32) -> bool {
        if c == 0x22 && self.is_quote(self.p) {
            self.quote();
        } else if is_space(c) {
            self.pop_state();
            self.p += if c == 0x0d && self.b(self.p + 1) == b'\n' {
                2
            } else {
                space_len(&self.text, self.p).max(1)
            };
        } else {
            let mut q = self.p + 1;
            while q < self.n && !self.space_at(q) {
                q += 1;
            }
            self.emit(K::Click, self.p, q);
        }
        true
    }

    fn callback_name(&mut self, c: u32) -> bool {
        if c == 0x28 {
            let t = self.spaces(self.p + 1);
            self.pop_state();
            if self.b(t) == b')' {
                self.p = t + 1;
            } else {
                self.push_state(S::CALLBACKARGS);
                self.p += 1;
            }
        } else {
            let e = self.find(b'(', self.p);
            self.emit(K::CallbackName, self.p, e);
        }
        true
    }

    fn callback_args(&mut self, c: u32) -> bool {
        if c == 0x29 {
            self.pop_state();
            self.p += 1;
        } else {
            let e = self.find(b')', self.p);
            self.emit(K::CallbackArgs, self.p, e);
        }
        true
    }

    fn shape_data(&mut self, c: u32) -> bool {
        if c == 0x22 && self.is_quote(self.p) {
            self.push_state(S::SHAPE_DATA_STR);
            return self.token(K::ShapeData, 1);
        }
        if c == 0x7d {
            self.pop_state();
            return self.token(K::ShapeDataEnd, 1);
        }
        if c == 0x5e {
            return false;
        }
        let e = self.run_end_at(self.p + 1, SHAPE_DATA_STOP, true);
        self.emit(K::ShapeData, self.p, e);
        true
    }

    fn shape_data_str(&mut self, c: u32) -> bool {
        if c == 0x22 && self.is_quote(self.p) {
            self.pop_state();
            return self.token(K::ShapeData, 1);
        }
        let e = self.next_quote(self.p);
        self.emit(K::ShapeData, self.p, e);
        true
    }

    /// `has_class` on the dialect's table.
    pub(crate) fn class(&self, c: u32, flags: u8) -> bool {
        has_class(D::chars(), c, flags)
    }

    /// `ELLIPSE_STOP` for dialects' ellipse runs.
    pub(crate) const ELLIPSE_STOP: u8 = ELLIPSE_STOP;
}
