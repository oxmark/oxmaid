//! `parser/parser.ts`, `parser/parser-base.ts`, `parser/fragments.ts` and
//! `parser/builder.ts`: the ZenUML parser.
//!
//! Mermaid's parser goes on after an error to report more of them, and rejects the diagram in
//! the end: this one stops at the first. What Mermaid only warns about is accepted.

use std::collections::HashMap;

use super::lexer::{lex, Token, T};
use super::model::{
    Call, FragmentKind, Group, Kind, LateAlias, Participant, Section, Stmt, What, ZenumlModel,
    IMPLICIT_STARTER,
};
use crate::v13::core::parser_kit::ast_ids::esc;
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::js_trim;
use crate::v13::shared::parser::common_values::{acc_descr_value, acc_title_value};
use crate::Result;

/// The widest a participant may ask to be.
const MAX_PARTICIPANT_WIDTH: f64 = 2000.0;

/// `STMT_END`.
fn ends_statement(kind: T) -> bool {
    matches!(
        kind,
        T::Newline | T::Semi | T::RBrace | T::Eof | T::ZenComment
    )
}

fn is_trivia(kind: T) -> bool {
    matches!(kind, T::Comment | T::Emoji)
}

/// `METHOD_NAME_ALLOWED`.
fn names_a_method(kind: T) -> bool {
    matches!(
        kind,
        T::Ident
            | T::String
            | T::As
            | T::Group
            | T::New
            | T::Return
            | T::If
            | T::Else
            | T::Loop
            | T::Opt
            | T::Par
            | T::Try
            | T::Catch
            | T::Finally
            | T::Critical
            | T::Section
            | T::Ref
            | T::Modifier
            | T::Literal
            | T::Header
    )
}

/// `decodeString`: the text of a `"…"` token, `None` when it is not closed.
fn decode_string(raw: &str) -> Option<String> {
    let body = raw.strip_prefix('"')?.strip_suffix('"')?;
    let slashes = body.bytes().rev().take_while(|&c| c == b'\\').count();
    if slashes % 2 == 1 {
        return None;
    }
    if !body.contains(['\\', '"']) {
        return Some(body.to_string());
    }
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\\', Some(&next)) => {
                out.push(match next {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    c => c,
                });
                chars.next();
            }
            ('"', Some('"')) => {
                out.push('"');
                chars.next();
            }
            _ => out.push(c),
        }
    }
    Some(out)
}

/// `/^"(?:[^"\\]|\\.|"")*"$/`, then `decodeString`: the text of a label that is one string.
pub(super) fn whole_string(text: &str) -> Option<String> {
    let body = text.strip_prefix('"')?.strip_suffix('"')?;
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        let ok = match c {
            '"' => chars.next() == Some('"'),
            '\\' => !matches!(
                chars.next(),
                None | Some('\n' | '\r' | '\u{2028}' | '\u{2029}')
            ),
            _ => true,
        };
        if !ok {
            return None;
        }
    }
    decode_string(text)
}

/// `decodeDivider`.
fn decode_divider(raw: &str) -> String {
    let text = js_trim(raw);
    let text = text.strip_prefix("==").unwrap_or(text);
    js_trim(text.strip_suffix("==").unwrap_or(text)).to_string()
}

/// The shape and names written before a participant (`MutableParticipantPrefix`), with its
/// colour and width.
struct Attributes {
    kind: Kind,
    annotator: Option<String>,
    stereotype: Option<String>,
    is_starter: bool,
    color: Option<String>,
    width: Option<f64>,
}

impl Attributes {
    fn new(kind: Kind) -> Self {
        Attributes {
            kind,
            annotator: None,
            stereotype: None,
            is_starter: false,
            color: None,
            width: None,
        }
    }
}

/// `AssignmentInfo`.
#[derive(Clone, Default)]
struct Assign {
    assignee: Option<String>,
    assignee_type: Option<String>,
}

/// `FragmentContext`: the active caller, the one before it and the nesting depth.
#[derive(Clone, Copy)]
struct Ctx<'c> {
    caller: Option<&'c str>,
    parent: Option<&'c str>,
    depth: usize,
}

struct Parser<'a> {
    src: &'a str,
    limits: &'a Limits,
    tokens: Vec<Token>,
    pos: usize,
    comments: Vec<&'a str>,
    explicit_starter_ends_head: bool,
    /// Whether the `(` at each index has its `)`, from the first one read on.
    matched_parens: Option<Vec<bool>>,
    model: ZenumlModel,
    by_id: HashMap<String, usize>,
    emoji: HashMap<String, String>,
    mentions: HashMap<String, usize>,
    edges: HashMap<(String, String), usize>,
    fragments: [usize; 8],
    groups: usize,
    refs: usize,
    dividers: usize,
    statements: usize,
}

/// `parseZenuml`.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<ZenumlModel> {
    let mut p = Parser {
        src,
        limits,
        tokens: lex(src, pre.body_start, &pre.directives),
        pos: 0,
        comments: Vec::new(),
        explicit_starter_ends_head: false,
        matched_parens: None,
        model: ZenumlModel::default(),
        by_id: HashMap::new(),
        emoji: HashMap::new(),
        mentions: HashMap::new(),
        edges: HashMap::new(),
        fragments: [0; 8],
        groups: 0,
        refs: 0,
        dividers: 0,
        statements: 0,
    };
    p.pos = p.skip(0);
    p.header()?;
    let mut statements = Vec::new();
    let root = Ctx {
        caller: None,
        parent: None,
        depth: 0,
    };
    p.statements(root, &mut statements)?;
    let mut model = p.model;
    for participant in &mut model.participants {
        participant.emoji = p.emoji.remove(&participant.id);
    }
    model.size = model.edge_count + p.fragments.iter().sum::<usize>() + p.refs;
    model.statements = statements;
    if model.title.is_none() {
        model.title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    }
    Ok(model)
}

impl<'a> Parser<'a> {
    // The cursor.

    fn skip(&self, mut i: usize) -> usize {
        let last = self.tokens.len() - 1;
        while i < last && is_trivia(self.tokens[i].kind) {
            i += 1;
        }
        i.min(last)
    }

    fn token(&self) -> Token {
        self.tokens[self.pos]
    }

    fn kind(&self) -> T {
        self.token().kind
    }

    fn at(&self, kind: T) -> bool {
        self.kind() == kind
    }

    fn text(&self) -> &'a str {
        let t = self.token();
        &self.src[t.start..t.end]
    }

    fn next(&mut self) {
        self.pos = self.skip(self.pos + 1);
    }

    fn eat(&mut self, kind: T) -> bool {
        let found = self.at(kind);
        if found {
            self.next();
        }
        found
    }

    /// `peekKind`: the kind of the `n`th token that is not trivia after this one.
    fn peek(&self, n: usize) -> T {
        let mut i = self.pos;
        for _ in 0..n {
            i = self.skip(i + 1);
        }
        self.tokens[i].kind
    }

    /// `atEditableEnd`: whether only blank lines follow.
    fn at_editable_end(&self, from: usize) -> bool {
        self.tokens[from.min(self.tokens.len())..]
            .iter()
            .find(|t| t.kind != T::Newline && !is_trivia(t.kind))
            .is_none_or(|t| t.kind == T::Eof)
    }

    // Errors.

    fn found(&self) -> String {
        match self.kind() {
            T::Eof => "the end of the text".to_string(),
            T::Newline => "a line break".to_string(),
            _ => {
                let text = js_trim(self.text());
                let line = text.split('\n').next().unwrap_or("");
                let short: String = line.chars().take(24).collect();
                if short.len() < text.len() {
                    format!("`{short}…`")
                } else {
                    format!("`{short}`")
                }
            }
        }
    }

    fn fail<R>(&self, message: impl Into<String>) -> Result<R> {
        Err(syntax_error(self.src, self.token().start, message))
    }

    fn expected<R>(&self, what: &str) -> Result<R> {
        self.fail(format!("Expected {what}, got {}.", self.found()))
    }

    fn unclosed_string<R>(&self) -> Result<R> {
        self.fail("Unclosed string literal; add a closing `\"` before the end of the line.")
    }

    fn check_depth(&self, depth: usize) -> Result<()> {
        if depth > self.limits.max_depth {
            return Err(limit_error(format!(
                "The diagram is nested {depth} deep here, over the limit of {}. The limit is set by the page or app that renders the diagram.",
                self.limits.max_depth
            )));
        }
        Ok(())
    }

    // Names and texts.

    fn take_comment(&mut self) -> Option<String> {
        if self.comments.is_empty() {
            return None;
        }
        Some(std::mem::take(&mut self.comments).join("\n"))
    }

    fn skip_separators(&mut self, collect: bool) {
        loop {
            match self.kind() {
                T::Newline | T::Semi | T::Wrapper => {}
                T::ZenComment => {
                    if collect {
                        // `decodeComment`
                        let body = self.text().strip_prefix("//").unwrap_or("");
                        self.comments.push(body.strip_prefix(' ').unwrap_or(body));
                    }
                }
                _ => return,
            }
            self.next();
        }
    }

    fn skip_newlines(&mut self) {
        while self.at(T::Newline) || self.at(T::Wrapper) {
            self.next();
        }
    }

    fn string_token(&mut self) -> Result<String> {
        let Some(text) = decode_string(self.text()) else {
            return self.unclosed_string();
        };
        self.next();
        Ok(text)
    }

    /// `emojiBefore`: the `[emoji]` right before the token, as written.
    fn emoji_before(&self) -> Option<&'a str> {
        let t = self.tokens.get(self.pos.checked_sub(1)?)?;
        (t.kind == T::Emoji).then(|| &self.src[t.start..t.end])
    }

    /// `leadingLabelEmoji`: the shortcodes among the trivia before the token.
    fn leading_label_emoji(&self) -> String {
        let mut from = self.pos;
        while from > 0 && is_trivia(self.tokens[from - 1].kind) {
            from -= 1;
        }
        let names: Vec<&str> = self.tokens[from..self.pos]
            .iter()
            .filter(|t| t.kind == T::Emoji)
            .map(|t| &self.src[t.start..t.end])
            .collect();
        names.join(" ")
    }

    /// `noteEmoji`: the first shortcode before a name wins.
    fn note_emoji(&mut self, id: &str, written: Option<&str>) {
        if let Some(e) = written {
            let name = js_trim(&e[1..e.len() - 1]).to_string();
            self.emoji.entry(id.to_string()).or_insert(name);
        }
    }

    fn plain_name(&mut self, what: &str) -> Result<String> {
        match self.kind() {
            T::Ident => {
                let name = self.text().to_string();
                self.next();
                Ok(name)
            }
            T::String => self.string_token(),
            _ => self.expected(what),
        }
    }

    fn name(&mut self, what: &str) -> Result<String> {
        let emoji = self.emoji_before();
        let name = self.plain_name(what)?;
        self.note_emoji(&name, emoji);
        Ok(name)
    }

    fn method_name(&mut self) -> Result<String> {
        if !names_a_method(self.kind()) {
            return self.expected("a method name after `.`");
        }
        let emoji = self.emoji_before().unwrap_or("");
        let name = if self.at(T::String) {
            self.string_token()?
        } else {
            let name = self.text().to_string();
            self.next();
            name
        };
        Ok(format!("{emoji}{name}"))
    }

    fn has_closing_paren(&mut self) -> bool {
        let (pos, tokens) = (self.pos, &self.tokens);
        self.matched_parens.get_or_insert_with(|| {
            let mut open = Vec::new();
            let mut matched = vec![false; tokens.len()];
            for (i, t) in tokens.iter().enumerate().skip(pos) {
                match t.kind {
                    T::LParen => open.push(i),
                    T::RParen => {
                        if let Some(i) = open.pop() {
                            matched[i] = true;
                        }
                    }
                    _ => {}
                }
            }
            matched
        })[pos]
    }

    /// `readParenText`: the text between a `(` and its `)`. Without one it ends with the line.
    fn paren_text(&mut self, what: &str, reject_open_at_eof: bool) -> Result<String> {
        let matched = self.has_closing_paren();
        let open = self.token();
        self.next();
        let mut depth = 1usize;
        while !self.at(T::Eof) {
            match self.kind() {
                T::Newline if !matched => break,
                T::RParen if depth == 1 => {
                    let text = js_trim(&self.src[open.end..self.token().start]);
                    self.next();
                    return Ok(text.to_string());
                }
                T::LParen => depth += 1,
                T::RParen => depth -= 1,
                T::String if decode_string(self.text()).is_none() => return self.unclosed_string(),
                _ => {}
            }
            self.next();
        }
        if reject_open_at_eof && self.at(T::Eof) {
            return Err(syntax_error(
                self.src,
                open.start,
                format!("Unclosed `(` in {what}; expected `)`."),
            ));
        }
        let end = self.token().start.max(open.end);
        Ok(js_trim(&self.src[open.end..end]).to_string())
    }

    fn optional_args(&mut self, what: &str) -> Result<Option<String>> {
        if !self.at(T::LParen) {
            return Ok(None);
        }
        self.paren_text(what, false).map(Some)
    }

    fn async_label(&mut self) -> String {
        let mut label = String::new();
        if self.eat(T::Colon) && self.at(T::AsyncText) {
            label = js_trim(self.text()).to_string();
            self.next();
        }
        label
    }

    // The model (`ZenumlBuilder`).

    /// `topLevelCaller`.
    fn caller(&mut self, ctx: Ctx<'_>) -> String {
        if let Some(c) = ctx.caller {
            return c.to_string();
        }
        if let Some(s) = &self.model.starter {
            return s.clone();
        }
        self.model.has_implicit_starter = true;
        IMPLICIT_STARTER.to_string()
    }

    fn participant_ast(&mut self, id: &str) -> String {
        let n = match self.mentions.get_mut(id) {
            Some(n) => {
                *n += 1;
                *n
            }
            None => {
                self.mentions.insert(id.to_string(), 1);
                1
            }
        };
        if n == 1 {
            format!("p:{}", esc(id))
        } else {
            format!("p:{}@{n}", esc(id))
        }
    }

    /// The participant `id`, added when it is new.
    fn participant(&mut self, id: &str, ast: &str) -> Result<usize> {
        if let Some(&i) = self.by_id.get(id) {
            return Ok(i);
        }
        let i = self.model.participants.len();
        if i >= self.limits.max_nodes {
            return Err(limit_error(format!(
                "The diagram has more than {} participants, the limit. The limit is set by the page or app that renders the diagram.",
                self.limits.max_nodes
            )));
        }
        self.by_id.insert(id.to_string(), i);
        self.model
            .participants
            .push(Participant::implied(id, ast.to_string()));
        Ok(i)
    }

    fn ref_participant(&mut self, id: &str) -> Result<()> {
        let ast = self.participant_ast(id);
        self.participant(id, &ast).map(drop)
    }

    /// `declareParticipant`: gives the declaration's AST id.
    fn declare(&mut self, id: &str, label: Option<String>, attrs: Attributes) -> Result<String> {
        let ast = self.participant_ast(id);
        let i = self.participant(id, &ast)?;
        let p = &mut self.model.participants[i];
        p.explicit = true;
        if let Some(label) = label {
            p.label = label;
        }
        if attrs.kind != Kind::Participant {
            p.kind = attrs.kind;
        }
        p.annotator = attrs.annotator.or(p.annotator.take());
        p.stereotype = attrs.stereotype.or(p.stereotype.take());
        p.color = attrs.color.or(p.color.take());
        p.width = attrs.width.or(p.width);
        if attrs.is_starter {
            self.model.starter = Some(id.to_string());
        }
        Ok(ast)
    }

    fn message_ast(&mut self, from: &str, to: &str) -> Result<String> {
        self.model.edge_count += 1;
        if self.model.edge_count > self.limits.max_edges {
            return Err(limit_error(format!(
                "The diagram has more than {} messages, the limit. The limit is set by the page or app that renders the diagram.",
                self.limits.max_edges
            )));
        }
        let n = self
            .edges
            .entry((from.to_string(), to.to_string()))
            .or_insert(0);
        *n += 1;
        Ok(if *n == 1 {
            format!("m:{}>{}", esc(from), esc(to))
        } else {
            format!("m:{}>{}#{n}", esc(from), esc(to))
        })
    }

    fn stmt_ast(&mut self) -> String {
        self.statements += 1;
        format!("st:{}", self.statements)
    }

    // Statements.

    fn header(&mut self) -> Result<()> {
        while matches!(self.kind(), T::Newline | T::ZenComment | T::Wrapper) {
            self.next();
        }
        if !self.eat(T::Header) {
            return self.expected("`zenuml` to start the diagram");
        }
        match self.kind() {
            T::Newline | T::Semi | T::Eof | T::ZenComment => Ok(()),
            _ => self.expected("a line break after `zenuml`"),
        }
    }

    /// `parseStatements`: up to the end of the text or, in a block, its `}`.
    fn statements(&mut self, ctx: Ctx<'_>, out: &mut Vec<Stmt>) -> Result<()> {
        loop {
            self.skip_separators(true);
            match self.kind() {
                T::Eof => break,
                T::RBrace if ctx.depth > 0 => break,
                T::RBrace => return self.fail("Unexpected `}` with no matching `{`."),
                _ => self.statement(ctx, out)?,
            }
        }
        self.comments.clear();
        Ok(())
    }

    fn statement(&mut self, ctx: Ctx<'_>, out: &mut Vec<Stmt>) -> Result<()> {
        match self.kind() {
            T::Title => {
                self.comments.clear();
                self.next();
                let mut text = "";
                if self.at(T::TitleText) {
                    text = js_trim(self.text());
                    self.next();
                }
                self.model.title = Some(text.to_string());
                self.stmt_ast();
                Ok(())
            }
            T::AccTitle => {
                self.comments.clear();
                self.model.acc_title = acc_title_value(self.text());
                self.stmt_ast();
                self.next();
                Ok(())
            }
            T::AccDescr => self.acc_descr(),
            T::Divider => {
                let comment = self.take_comment();
                let label = decode_divider(self.text());
                self.next();
                self.dividers += 1;
                out.push(Stmt {
                    empty_after: 0,
                    ast: format!("div:{}", self.dividers),
                    comment,
                    what: What::Divider { label },
                });
                Ok(())
            }
            T::Group => self.group(ctx.depth),
            T::If => self.if_fragment(ctx, out),
            T::Loop | T::Opt | T::Par | T::Critical | T::LBrace | T::Section => {
                self.single_section(ctx, out)
            }
            T::Try => self.try_fragment(ctx, out),
            T::Ref => self.reference(out),
            T::Return => self.keyword_return(ctx, out),
            T::New => self.create(ctx, Assign::default(), out),
            T::Annotator => self.annotated(ctx, out),
            T::Stereotype => self.declaration(ctx, Some(out), false),
            T::Modifier => self.modified(ctx, out),
            T::Ident | T::String => self.named(ctx, out),
            _ => self.fail(format!("Unexpected {}.", self.found())),
        }
    }

    fn acc_descr(&mut self) -> Result<()> {
        self.comments.clear();
        let raw = self.text();
        let block = raw["accDescr".len()..]
            .trim_start_matches([' ', '\t'])
            .starts_with('{');
        if block && !js_trim(raw).ends_with('}') {
            return self.fail("Unclosed `accDescr {` block: expected a closing `}`.");
        }
        self.model.acc_descr = acc_descr_value(raw);
        self.stmt_ast();
        self.next();
        Ok(())
    }

    /// `parseBlock`.
    fn block(&mut self, ctx: Ctx<'_>, body_required: bool) -> Result<Vec<Stmt>> {
        let mut out = Vec::new();
        if !self.at(T::LBrace) {
            // `if(x)` or `par` without a body yet is drawn empty.
            return if body_required {
                self.expected("`{` to open a block")
            } else {
                Ok(out)
            };
        }
        self.next();
        let depth = ctx.depth + 1;
        self.check_depth(depth)?;
        self.statements(Ctx { depth, ..ctx }, &mut out)?;
        self.eat(T::RBrace);
        Ok(out)
    }

    // Participants and groups.

    fn annotated(&mut self, ctx: Ctx<'_>, out: &mut Vec<Stmt>) -> Result<()> {
        match self.text().to_ascii_lowercase().as_str() {
            "@return" | "@reply" => self.annotated_return(out),
            "@starter" if self.peek(1) == T::LParen => {
                self.explicit_starter_ends_head = true;
                self.starter_call()
            }
            _ => self.declaration(ctx, Some(out), false),
        }
    }

    fn starter_call(&mut self) -> Result<()> {
        self.comments.clear();
        self.next();
        self.next();
        self.skip_newlines();
        let target = self.name("a starter participant name")?;
        self.skip_newlines();
        if !self.eat(T::RParen) {
            return self.expected("`)` after starter participant");
        }
        let mut attrs = Attributes::new(Kind::Starter);
        attrs.is_starter = true;
        self.declare(&target, None, attrs).map(drop)
    }

    /// `parseParticipantDecl` outside a group; `out` are the statements it is among.
    fn declaration(
        &mut self,
        ctx: Ctx<'_>,
        out: Option<&Vec<Stmt>>,
        anonymous_section: bool,
    ) -> Result<()> {
        let after = out
            .filter(|_| ctx.depth == 0)
            .and_then(|s| s.last())
            .map(|s| s.ast.clone());
        self.participant_decl(after, anonymous_section).map(drop)
    }

    fn participant_decl(
        &mut self,
        after: Option<String>,
        anonymous_section: bool,
    ) -> Result<String> {
        self.comments.clear();
        let mut attrs = Attributes::new(Kind::Participant);
        loop {
            match self.kind() {
                T::Stereotype => {
                    let text = self.text();
                    let inner = text.get(2..text.len().saturating_sub(2)).unwrap_or("");
                    attrs.stereotype = Some(js_trim(inner).to_string());
                }
                T::Annotator => {
                    let raw = &self.text()[1..];
                    match Kind::of_annotator(raw) {
                        Kind::Starter => {
                            attrs.is_starter = true;
                            if attrs.kind == Kind::Participant {
                                attrs.kind = Kind::Starter;
                            }
                        }
                        kind => {
                            attrs.kind = kind;
                            attrs.annotator = Some(raw.to_string());
                        }
                    }
                }
                _ => break,
            }
            self.next();
        }
        let name = self.name("a participant name")?;
        let mut alias = None;
        // `A as` at the end of the text: the alias is still being typed.
        if self.eat(T::As) && !self.at_editable_end(self.pos) {
            alias = Some(self.alias()?);
        }
        loop {
            match self.kind() {
                T::Color => attrs.color = Some(self.text().to_string()),
                T::Number => {
                    let width = self.text().parse().unwrap_or(f64::INFINITY);
                    if width > 0.0 && width <= MAX_PARTICIPANT_WIDTH {
                        attrs.width = Some(width);
                    }
                }
                _ => break,
            }
            self.next();
        }
        if self.text() == "-" && self.at_editable_end(self.pos + 1) {
            self.next();
        }
        let another = matches!(
            self.kind(),
            T::Ident | T::String | T::Annotator | T::Stereotype
        ) || (anonymous_section && self.at(T::LBrace));
        if !another && !ends_statement(self.kind()) {
            return self.fail(format!(
                "Unexpected {} after participant declaration.",
                self.found()
            ));
        }
        let late = match (after, &alias) {
            (Some(after), Some(label))
                if !attrs.is_starter && attrs.color.is_none() && attrs.width.is_none() =>
            {
                let previous = self.by_id.get(&name).map(|&i| Participant {
                    emoji: self.emoji.get(&name).cloned(),
                    ..self.model.participants[i].clone()
                });
                Some((after, label.clone(), previous))
            }
            _ => None,
        };
        let ast = self.declare(&name, alias, attrs)?;
        if let Some((after, label, previous)) = late {
            self.model.late_aliases.push(LateAlias {
                after,
                ast,
                name: name.clone(),
                label,
                previous,
            });
        }
        Ok(name)
    }

    fn alias(&mut self) -> Result<String> {
        match self.kind() {
            T::String => self.string_token(),
            T::Ident => {
                let text = self.text().to_string();
                self.next();
                Ok(text)
            }
            _ => self.expected("a participant alias after `as`"),
        }
    }

    fn group_color(&mut self) -> Option<String> {
        let start = self.token().start;
        let mut end = self.token().end;
        self.next();
        while self.token().start == end && matches!(self.kind(), T::Ident | T::Number) {
            end = self.token().end;
            self.next();
        }
        let color = &self.src[start..end];
        let hex = &color[1..];
        (matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|c| c.is_ascii_hexdigit()))
            .then(|| color.to_string())
    }

    fn group(&mut self, depth: usize) -> Result<()> {
        self.comments.clear();
        self.next();
        let mut color = None;
        let mut label: Option<String> = None;
        loop {
            if self.at(T::Color) || self.text() == "#" {
                color = self.group_color().or(color);
            } else if self.at(T::Ident) || self.at(T::String) {
                let emoji = self.emoji_before();
                let name = self.plain_name("a group name")?;
                let part = emoji.map_or(name.clone(), |e| format!("{e} {name}"));
                label = Some(label.map_or(part.clone(), |l| format!("{l} {part}")));
            } else {
                break;
            }
        }
        self.skip_newlines();
        if !self.eat(T::LBrace) {
            return self.expected("`{` to open `group`");
        }
        self.groups += 1;
        let id = format!("g:{}", self.groups);
        self.check_depth(depth + 1)?;
        let mut participants = Vec::new();
        let mut nested = false;
        loop {
            self.skip_separators(false);
            match self.kind() {
                T::Eof | T::RBrace => break,
                T::Group => {
                    // Groups do not nest: the inner one is drawn on its own.
                    nested = true;
                    self.group(depth + 1)?;
                }
                _ => {
                    let id = self.participant_decl(None, false)?;
                    if !nested {
                        participants.push(id);
                    }
                }
            }
        }
        let closed = self.eat(T::RBrace) && !nested;
        if closed || !participants.is_empty() {
            self.model.groups.push(Group {
                id,
                label,
                color,
                participants,
            });
        }
        Ok(())
    }

    // Messages.

    fn modified(&mut self, ctx: Ctx<'_>, out: &mut Vec<Stmt>) -> Result<()> {
        let word = self.text();
        self.next();
        if word == "await" {
            return self.call_rhs(ctx, Assign::default(), out);
        }
        let mut assignee = self.name("a variable name")?;
        let mut assignee_type = None;
        if self.at(T::Ident) && self.peek(1) == T::Equals {
            assignee_type = Some(assignee);
            assignee = self.text().to_string();
            self.next();
        }
        if !self.eat(T::Equals) {
            return self.expected("`=` in variable assignment");
        }
        self.assigned_call(ctx, assignee, assignee_type, out)
    }

    fn assigned_call(
        &mut self,
        ctx: Ctx<'_>,
        assignee: String,
        assignee_type: Option<String>,
        out: &mut Vec<Stmt>,
    ) -> Result<()> {
        if self.at(T::Modifier) && self.text() == "await" {
            self.next();
        }
        let assign = Assign {
            assignee: Some(assignee),
            assignee_type,
        };
        self.call_rhs(ctx, assign, out)
    }

    /// `parseIdentOrStringStatement`.
    fn named(&mut self, ctx: Ctx<'_>, out: &mut Vec<Stmt>) -> Result<()> {
        let next = self.peek(1);
        match next {
            T::Arrow => self.arrow(ctx, out),
            T::ReturnArrow => {
                let comment = self.take_comment();
                let from = self.name("a sender participant")?;
                self.ref_participant(&from)?;
                self.next();
                self.explicit_return(from, "a target participant after `-->`", comment, out)
            }
            T::Colon => {
                let from = self.caller(ctx);
                self.async_message(from, "a target participant", out)
            }
            T::Dot => self.sync_call(ctx, Assign::default(), out),
            T::LParen => self.self_call(ctx, Assign::default(), out),
            T::Equals => {
                let assignee = self.name("a variable name")?;
                self.next();
                self.assigned_call(ctx, assignee, None, out)
            }
            T::Ident if self.at(T::Ident) && self.peek(2) == T::Equals => {
                let assignee_type = self.text().to_string();
                self.next();
                let assignee = self.text().to_string();
                self.next();
                self.next();
                self.assigned_call(ctx, assignee, Some(assignee_type), out)
            }
            _ => {
                let head = ctx.depth == 0 && !self.explicit_starter_ends_head && out.is_empty();
                if head || matches!(next, T::As | T::Color | T::Number) {
                    self.declaration(ctx, Some(out), ctx.depth == 0)
                } else {
                    self.bare_self_call(ctx, Assign::default(), out)
                }
            }
        }
    }

    fn call_rhs(&mut self, ctx: Ctx<'_>, assign: Assign, out: &mut Vec<Stmt>) -> Result<()> {
        if self.at(T::New) {
            return self.create(ctx, assign, out);
        }
        if self.at(T::Ident) || self.at(T::String) {
            match self.peek(1) {
                T::Arrow => {
                    let sender = self.name("a sender participant")?;
                    self.ref_participant(&sender)?;
                    self.next();
                    let ctx = Ctx {
                        caller: Some(&sender),
                        ..ctx
                    };
                    return if self.at(T::New) {
                        self.create(ctx, assign, out)
                    } else {
                        self.sync_call(ctx, assign, out)
                    };
                }
                T::Dot => return self.sync_call(ctx, assign, out),
                T::LParen => return self.self_call(ctx, assign, out),
                k if ends_statement(k) => return self.bare_self_call(ctx, assign, out),
                _ => {}
            }
        }
        self.expected("a method call or `new` expression")
    }

    fn arrow(&mut self, ctx: Ctx<'_>, out: &mut Vec<Stmt>) -> Result<()> {
        let from = self.name("a sender participant")?;
        self.ref_participant(&from)?;
        self.next();
        let what = "a target participant after `->`";
        if self.at(T::Newline) {
            return self.expected(what);
        }
        let named = self.at(T::Ident) || self.at(T::String);
        let call = Ctx {
            caller: Some(&from),
            ..ctx
        };
        if self.at(T::New) {
            return self.create(call, Assign::default(), out);
        }
        if named && self.peek(1) == T::Dot {
            return self.sync_call(call, Assign::default(), out);
        }
        self.async_message(from, what, out)
    }

    /// `readArrowTarget`: the target, its label and the message's AST id.
    fn arrow_target(&mut self, from: &str, what: &str) -> Result<(String, String, String)> {
        let to = self.name(what)?;
        self.ref_participant(&to)?;
        let label = self.async_label();
        let ast = self.message_ast(from, &to)?;
        Ok((to, label, ast))
    }

    fn async_message(&mut self, from: String, what: &str, out: &mut Vec<Stmt>) -> Result<()> {
        let comment = self.take_comment();
        let (to, label, ast) = self.arrow_target(&from, what)?;
        out.push(Stmt {
            empty_after: 0,
            ast,
            comment,
            what: What::Async { from, to, label },
        });
        Ok(())
    }

    fn explicit_return(
        &mut self,
        from: String,
        what: &str,
        comment: Option<String>,
        out: &mut Vec<Stmt>,
    ) -> Result<()> {
        let (to, label, ast) = self.arrow_target(&from, what)?;
        out.push(Stmt {
            empty_after: 0,
            ast,
            comment,
            what: What::Return {
                from,
                to,
                label,
                explicit_arrow: true,
            },
        });
        Ok(())
    }

    fn annotated_return(&mut self, out: &mut Vec<Stmt>) -> Result<()> {
        self.next();
        self.skip_separators(true);
        let comment = self.take_comment();
        let from = self.name("a sender participant after `@return`")?;
        self.ref_participant(&from)?;
        if !self.eat(T::Arrow) && !self.eat(T::ReturnArrow) {
            return self.expected("`->` or `-->` in `@return` message");
        }
        self.explicit_return(from, "a target participant", comment, out)
    }

    /// `parseReturn`: a `return value` line.
    fn keyword_return(&mut self, ctx: Ctx<'_>, out: &mut Vec<Stmt>) -> Result<()> {
        let comment = self.take_comment();
        self.next();
        let prefix = self.leading_label_emoji();
        let start = self.token().start;
        let mut end = start;
        while !ends_statement(self.kind()) {
            if self.at(T::String) && decode_string(self.text()).is_none() {
                return self.unclosed_string();
            }
            end = self.token().end;
            self.next();
        }
        let text = js_trim(&self.src[start..end]);
        let value = whole_string(text).unwrap_or_else(|| text.to_string());
        let label = if !prefix.is_empty() && !value.is_empty() {
            format!("{prefix} {value}")
        } else {
            prefix + &value
        };
        let from = self.caller(ctx);
        let to = ctx.parent.map_or_else(|| from.clone(), str::to_string);
        let ast = self.message_ast(&from, &to)?;
        out.push(Stmt {
            empty_after: 0,
            ast,
            comment,
            what: What::Return {
                from,
                to,
                label,
                explicit_arrow: false,
            },
        });
        Ok(())
    }

    /// `finishCall`: the call's AST id, its body and its statement.
    fn finish_call(
        &mut self,
        mut call: Call,
        assign: Assign,
        comment: Option<String>,
        creation_label: Option<String>,
        depth: usize,
        out: &mut Vec<Stmt>,
    ) -> Result<()> {
        let ast = self.message_ast(&call.from, &call.to)?;
        if call.create {
            if let Some(&i) = self.by_id.get(&call.to) {
                self.model.participants[i]
                    .created_by
                    .get_or_insert_with(|| ast.clone());
            }
        }
        call.assignee = assign.assignee;
        call.assignee_type = assign.assignee_type;
        call.has_block = self.at(T::LBrace);
        if call.has_block {
            let ctx = Ctx {
                caller: Some(&call.to),
                parent: Some(&call.from),
                depth,
            };
            call.statements = self.block(ctx, false)?;
        } else if let Some(label) = creation_label {
            self.model.creation_labels.insert(ast.clone(), label);
        }
        out.push(Stmt {
            empty_after: 0,
            ast,
            comment,
            what: What::Call(Box::new(call)),
        });
        Ok(())
    }

    fn sync_call(&mut self, ctx: Ctx<'_>, assign: Assign, out: &mut Vec<Stmt>) -> Result<()> {
        let comment = self.take_comment();
        let to = self.name("a target participant")?;
        self.ref_participant(&to)?;
        if !self.eat(T::Dot) {
            return self.expected("`.` before method name");
        }
        // `readCallChain`: `a().b(x)` is one call, named with the whole chain.
        let mut method = String::new();
        let mut args = None;
        if !self.at_editable_end(self.pos) {
            method = self.method_name()?;
            args = self.optional_args("method arguments")?;
            while self.eat(T::Dot) {
                if let Some(a) = args.take() {
                    method.push('(');
                    method.push_str(&a);
                    method.push(')');
                }
                method.push('.');
                method.push_str(&self.method_name()?);
                args = self.optional_args("method arguments")?;
            }
        }
        let call = Call {
            from: self.caller(ctx),
            to,
            method,
            args,
            ..Call::default()
        };
        self.finish_call(call, assign, comment, None, ctx.depth, out)
    }

    fn call_to_self(&mut self, ctx: Ctx<'_>, method: String, args: Option<String>) -> Call {
        let active = self.caller(ctx);
        Call {
            from: active.clone(),
            to: active,
            targets_virtual_starter: ctx.depth == 0 && self.explicit_starter_ends_head,
            method,
            args,
            ..Call::default()
        }
    }

    fn self_call(&mut self, ctx: Ctx<'_>, assign: Assign, out: &mut Vec<Stmt>) -> Result<()> {
        let comment = self.take_comment();
        let method = self.method_name()?;
        let args = self.optional_args("method arguments")?;
        let call = self.call_to_self(ctx, method, args);
        self.finish_call(call, assign, comment, None, ctx.depth, out)
    }

    /// `parseBareSelfCall`: `doWork` or `doWork { … }`.
    fn bare_self_call(&mut self, ctx: Ctx<'_>, assign: Assign, out: &mut Vec<Stmt>) -> Result<()> {
        let comment = self.take_comment();
        let emoji = self.emoji_before().unwrap_or("");
        let name = self.plain_name("a method name")?;
        let call = self.call_to_self(ctx, format!("{emoji}{name}"), None);
        self.finish_call(call, assign, comment, None, ctx.depth, out)
    }

    fn create(&mut self, ctx: Ctx<'_>, assign: Assign, out: &mut Vec<Stmt>) -> Result<()> {
        let comment = self.take_comment();
        self.next();
        let emoji = self.emoji_before();
        let name = self.plain_name("a participant name after `new`")?;
        // An assigned creation is named `name:Type`: two objects of a type have two lifelines.
        let to = match &assign.assignee {
            Some(a) => format!("{a}:{name}"),
            None => name.clone(),
        };
        self.note_emoji(&to, emoji);
        self.ref_participant(&to)?;
        let args = self.optional_args("constructor arguments")?;
        let call = Call {
            create: true,
            from: self.caller(ctx),
            to,
            args,
            ..Call::default()
        };
        let label = emoji.map(|e| format!("{e} {name}"));
        self.finish_call(call, assign, comment, label, ctx.depth, out)
    }

    // Fragments.

    fn section(&mut self, kind: &str, label: Option<String>, statements: Vec<Stmt>) -> Section {
        Section {
            kind: kind.to_string(),
            label,
            statements,
            ast: self.stmt_ast(),
        }
    }

    fn fragment(
        &mut self,
        kind: FragmentKind,
        label: Option<String>,
        comment: Option<String>,
        sections: Vec<Section>,
        out: &mut Vec<Stmt>,
    ) {
        let n = &mut self.fragments[kind as usize];
        *n += 1;
        out.push(Stmt {
            empty_after: 0,
            ast: format!("f:{}#{n}", kind.name()),
            comment,
            what: What::Fragment {
                kind,
                label,
                sections,
            },
        });
    }

    fn if_fragment(&mut self, ctx: Ctx<'_>, out: &mut Vec<Stmt>) -> Result<()> {
        let comment = self.take_comment();
        self.next();
        let label = if self.at(T::LParen) {
            Some(self.paren_text("`if` condition", ctx.depth > 0)?)
        } else if self.at(T::LBrace) {
            None
        } else {
            return self.expected("`(` after `if`");
        };
        self.skip_newlines();
        let body = self.block(ctx, false)?;
        let mut sections = vec![self.section("if", label.clone(), body)];
        loop {
            self.skip_newlines();
            if !self.eat(T::Else) {
                break;
            }
            let else_if = self.eat(T::If);
            let label = if else_if {
                self.optional_args("`else if` condition")?
            } else {
                None
            };
            self.skip_newlines();
            let body = self.block(ctx, false)?;
            let kind = if else_if { "else if" } else { "else" };
            sections.push(self.section(kind, label, body));
            if !else_if {
                break;
            }
        }
        self.fragment(FragmentKind::Alt, label, comment, sections, out);
        Ok(())
    }

    fn fragment_label(&mut self, keyword: &str) -> Result<Option<String>> {
        let joined = |prefix: String, label: &str| {
            if prefix.is_empty() {
                label.to_string()
            } else if label.is_empty() {
                prefix
            } else {
                format!("{prefix} {label}")
            }
        };
        match self.kind() {
            T::LParen => self
                .paren_text(&format!("`{keyword}` label"), false)
                .map(Some),
            T::String => {
                let prefix = self.leading_label_emoji();
                let label = self.string_token()?;
                Ok(Some(joined(prefix, &label)))
            }
            T::Ident => {
                let prefix = self.leading_label_emoji();
                let start = self.token().start;
                let mut end = self.token().end;
                self.next();
                while self.at(T::Ident) || self.at(T::Number) {
                    end = self.token().end;
                    self.next();
                }
                Ok(Some(joined(prefix, js_trim(&self.src[start..end]))))
            }
            _ => Ok(None),
        }
    }

    fn single_section(&mut self, ctx: Ctx<'_>, out: &mut Vec<Stmt>) -> Result<()> {
        let comment = self.take_comment();
        let kind = match self.kind() {
            T::Loop => FragmentKind::Loop,
            T::Opt => FragmentKind::Opt,
            T::Par => FragmentKind::Par,
            T::Critical => FragmentKind::Critical,
            _ => FragmentKind::Section,
        };
        let mut keyword = "section";
        let mut label = None;
        if !self.at(T::LBrace) {
            keyword = self.text();
            self.next();
            label = self.fragment_label(keyword)?;
        }
        self.skip_newlines();
        let body = self.block(ctx, false)?;
        let sections = vec![self.section(keyword, label.clone(), body)];
        self.fragment(kind, label, comment, sections, out);
        Ok(())
    }

    fn try_fragment(&mut self, ctx: Ctx<'_>, out: &mut Vec<Stmt>) -> Result<()> {
        let comment = self.take_comment();
        self.next();
        self.skip_newlines();
        let body = self.block(ctx, true)?;
        let mut sections = vec![self.section("try", None, body)];
        loop {
            self.skip_newlines();
            if !self.eat(T::Catch) {
                break;
            }
            let label = self.optional_args("`catch` parameter")?;
            self.skip_newlines();
            let body = self.block(ctx, true)?;
            sections.push(self.section("catch", label, body));
        }
        if self.eat(T::Finally) {
            self.skip_newlines();
            let body = self.block(ctx, true)?;
            sections.push(self.section("finally", None, body));
        }
        self.fragment(FragmentKind::Try, None, comment, sections, out);
        Ok(())
    }

    fn ref_argument(&mut self, what: &str) -> Result<String> {
        if let Some(emoji) = self.emoji_before() {
            return self.fail(format!("Expected {what} in `ref(...)`, got `{emoji}`."));
        }
        self.plain_name(&format!("{what} in `ref(...)`"))
    }

    fn reference(&mut self, out: &mut Vec<Stmt>) -> Result<()> {
        let comment = self.take_comment();
        self.next();
        if !self.eat(T::LParen) {
            return self.expected("`(` after `ref`");
        }
        self.skip_newlines();
        let label = self.ref_argument("a title")?;
        let mut participants = Vec::new();
        self.skip_newlines();
        while self.eat(T::Comma) {
            self.skip_newlines();
            if self.at(T::RParen) {
                break;
            }
            participants.push(self.ref_argument("a participant name")?);
            self.skip_newlines();
        }
        if !self.eat(T::RParen) {
            return self.expected("`)` after `ref` arguments");
        }
        for id in &participants {
            self.ref_participant(id)?;
        }
        self.refs += 1;
        out.push(Stmt {
            empty_after: 0,
            ast: format!("ref:{}", self.refs),
            comment,
            what: What::Ref {
                participants,
                label,
            },
        });
        // `rejectRefTail`: a title after the `)` looks like a call of oneself.
        let caption = !ends_statement(self.kind())
            && (self.at(T::String) || self.emoji_before().is_some())
            && !matches!(
                self.peek(1),
                T::Dot
                    | T::LParen
                    | T::LBrace
                    | T::Arrow
                    | T::ReturnArrow
                    | T::Colon
                    | T::Equals
                    | T::As
                    | T::Color
                    | T::Number
            );
        if caption {
            return self.fail("Write the reference title as the first argument of `ref(...)`.");
        }
        Ok(())
    }
}
