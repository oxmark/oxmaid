use std::collections::{HashMap, HashSet};

use super::{Marker, ParticipantDetails, ZenUml};
use crate::config::DiagramConfig;
use crate::error::{Error, ErrorKind};
use crate::sequence::{LineType, Message, Participant, ParticipantBox, ParticipantKind, Placement};
use crate::{source, Result};

const STARTER: &str = "_STARTER_";
const MAX_NESTING: usize = 128;

enum Piece<'a> {
    Text(&'a str),
    Comment(&'a str),
    Open,
    Close,
}

struct Token<'a> {
    piece: Piece<'a>,
    line: usize,
}

struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    at: usize,
    model: ZenUml,
    indices: HashMap<String, usize>,
    created: HashSet<String>,
    pending: Vec<String>,
    statements: bool,
}

#[derive(Clone, Copy)]
struct Context<'a> {
    sender: &'a str,
    caller: Option<&'a str>,
}

/// Parses a ZenUML source, including its header and Mermaid front matter.
pub fn parse(src: &str) -> Result<ZenUml> {
    let source = source::split(src);
    let Some(header) = source.lines.first() else {
        return Err(Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"));
    };
    let Some(rest) = header.text.strip_prefix("zenuml") else {
        return Err(syntax(header.number, "expected `zenuml`"));
    };
    let mut prepared = rest.to_string();
    let mut previous = header.number;
    for line in &source.lines[1..] {
        prepared.extend(std::iter::repeat('\n').take(line.number - previous));
        prepared.push_str(line.text);
        previous = line.number;
    }
    let mut tokens = Vec::new();
    tokenize(&prepared, header.number, &mut tokens);
    let config = DiagramConfig::from_source(
        source.front_matter.as_deref(),
        &source.directives,
        "sequence",
    );
    let mut parser = Parser {
        tokens,
        at: 0,
        model: ZenUml::default(),
        indices: HashMap::new(),
        created: HashSet::new(),
        pending: Vec::new(),
        statements: false,
    };
    parser.model.sequence.title = config.title.clone();
    parser.model.sequence.config = config;
    parser.program()?;
    let actors = &mut parser.model.sequence.participants;
    for next in 1..actors.len() {
        actors[next - 1].next = Some(actors[next].id.clone());
        actors[next].prev = Some(actors[next - 1].id.clone());
    }
    if parser.model.sequence.participants.is_empty() {
        parser.use_actor(STARTER);
    }
    Ok(parser.model)
}

fn syntax(line: usize, message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Syntax, line, 1, message)
}

impl<'a> Parser<'a> {
    fn program(&mut self) -> Result<()> {
        while self.at < self.tokens.len() {
            if let Some(text) = self.text() {
                if let Some(title) = keyword(text, "title") {
                    self.model.sequence.title =
                        Some(title.trim_start_matches(':').trim().to_string());
                    self.pending.clear();
                    self.at += 1;
                    continue;
                }
                if let Some(title) = text.strip_prefix("accTitle:") {
                    self.model.sequence.acc_title = Some(title.trim().to_string());
                    self.pending.clear();
                    self.at += 1;
                    continue;
                }
                if let Some(description) = keyword(text, "accDescr") {
                    self.model.sequence.acc_descr =
                        Some(if let Some(value) = description.strip_prefix(':') {
                            self.at += 1;
                            value.trim().to_string()
                        } else {
                            self.access_description()?
                        });
                    self.pending.clear();
                    continue;
                }
                if let Some(rest) = keyword(text, "@Starter").or_else(|| keyword(text, "@starter"))
                {
                    let name = condition(rest)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| self.err("expected `@Starter(participant)`"))?;
                    let id = participant_name(name)
                        .ok_or_else(|| self.err("invalid starter participant"))?;
                    self.model.starter = Some(id.clone());
                    self.use_actor(&id);
                    self.pending.clear();
                    self.at += 1;
                    continue;
                }
                if let Some(rest) = keyword(text, "group") {
                    self.parse_group(rest)?;
                    self.pending.clear();
                    continue;
                }
                if !self.statements && !matches!(text, "@return" | "@reply") {
                    if let Some(decl) = declaration(text) {
                        self.declare(decl, None);
                        self.pending.clear();
                        self.at += 1;
                        continue;
                    }
                }
            }
            let starter = self
                .model
                .starter
                .clone()
                .unwrap_or_else(|| STARTER.to_string());
            let is_statement = self.statement(
                Context {
                    sender: &starter,
                    caller: None,
                },
                0,
            )?;
            self.statements |= is_statement;
        }
        Ok(())
    }

    fn access_description(&mut self) -> Result<String> {
        self.at += 1;
        self.open()?;
        let mut lines = Vec::new();
        while let Some(token) = self.tokens.get(self.at) {
            self.at += 1;
            match token.piece {
                Piece::Text(text) => lines.push(text),
                Piece::Close => return Ok(lines.join("\n")),
                _ => return Err(syntax(token.line, "invalid accessibility description")),
            }
        }
        Err(self.err("unclosed accessibility description"))
    }

    fn parse_group(&mut self, title: &str) -> Result<()> {
        let name = (!title.trim().is_empty()).then(|| unquote(title.trim()).to_string());
        self.at += 1;
        self.open()?;
        let index = self.model.sequence.boxes.len();
        self.model.sequence.boxes.push(ParticipantBox {
            name,
            fill: "transparent".to_string(),
            wrap: false,
            participants: Vec::new(),
        });
        while let Some(token) = self.tokens.get(self.at) {
            self.at += 1;
            match token.piece {
                Piece::Close => return Ok(()),
                Piece::Comment(_) => {}
                Piece::Text(text) => {
                    let decl = declaration(text).ok_or_else(|| {
                        syntax(token.line, "expected a participant declaration in a group")
                    })?;
                    self.declare(decl, Some(index));
                }
                Piece::Open => {
                    return Err(syntax(token.line, "a participant group cannot be nested"))
                }
            }
        }
        Err(self.err("unclosed participant group"))
    }

    fn declare(&mut self, declaration: Declaration, group: Option<usize>) {
        let Declaration { id, label, details } = declaration;
        let index = self.use_actor(&id);
        let actor = &mut self.model.sequence.participants[index];
        actor.description = label;
        actor.kind = details
            .annotation
            .as_deref()
            .map_or(ParticipantKind::Participant, |name| {
                ParticipantKind::from_name(&name.to_ascii_lowercase())
            });
        if let Some(old) = actor.group {
            self.model.sequence.boxes[old]
                .participants
                .retain(|p| p != &id);
        }
        actor.group = group;
        if let Some(index) = group {
            self.model.sequence.boxes[index]
                .participants
                .push(id.clone());
        }
        self.model.participants.insert(id, details);
    }

    fn use_actor(&mut self, id: &str) -> usize {
        if let Some(&i) = self.indices.get(id) {
            return i;
        }
        let actor = Participant {
            id: id.to_string(),
            name: id.to_string(),
            description: id.to_string(),
            wrap: false,
            kind: ParticipantKind::Participant,
            group: None,
            prev: None,
            next: None,
            links: Vec::new(),
            class: None,
            icon: None,
        };
        let actors = &mut self.model.sequence.participants;
        if id == STARTER {
            actors.insert(0, actor);
            for i in self.indices.values_mut() {
                *i += 1;
            }
            self.model
                .starter
                .get_or_insert_with(|| STARTER.to_string());
            self.indices.insert(id.to_string(), 0);
            0
        } else {
            let index = actors.len();
            actors.push(actor);
            self.indices.insert(id.to_string(), index);
            index
        }
    }

    fn statement(&mut self, ctx: Context<'_>, depth: usize) -> Result<bool> {
        let token = &self.tokens[self.at];
        let line = token.line;
        let text = match token.piece {
            Piece::Text(text) => text,
            Piece::Comment(text) => {
                self.pending.push(text.to_string());
                self.at += 1;
                return Ok(false);
            }
            Piece::Open | Piece::Close => return Err(syntax(line, "unexpected brace")),
        };
        self.at += 1;
        for (name, start, end) in [
            ("if", LineType::AltStart, LineType::AltEnd),
            ("while", LineType::LoopStart, LineType::LoopEnd),
            ("for", LineType::LoopStart, LineType::LoopEnd),
            ("forEach", LineType::LoopStart, LineType::LoopEnd),
            ("foreach", LineType::LoopStart, LineType::LoopEnd),
            ("loop", LineType::LoopStart, LineType::LoopEnd),
            ("par", LineType::ParStart, LineType::ParEnd),
            ("opt", LineType::OptStart, LineType::OptEnd),
            ("critical", LineType::CriticalStart, LineType::CriticalEnd),
            ("section", LineType::RectStart, LineType::RectEnd),
            ("try", LineType::BreakStart, LineType::BreakEnd),
        ] {
            let Some(rest) = keyword(text, name) else {
                continue;
            };
            let caption = condition(rest)
                .ok_or_else(|| syntax(line, format!("invalid condition for `{name}`")))?;
            self.comment(None);
            self.message(start, None, None, caption);
            self.block(ctx, depth, start == LineType::ParStart)?;
            self.branches(ctx, depth, start)?;
            self.message(end, None, None, "");
            return Ok(true);
        }
        if text.starts_with("==") && text.ends_with("==") {
            let at = self.model.sequence.messages.len();
            self.model.markers.insert(at, Marker::Divider);
            self.message(LineType::Autonumber, None, None, text);
            self.pending.clear();
            return Ok(true);
        }
        if let Some(rest) = keyword(text, "ref") {
            let args = condition(rest)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| syntax(line, "expected `ref(name, participants...)`"))?;
            let mut fields = split_outside(args, ',').into_iter();
            let label = unquote(fields.next().unwrap_or_default().trim());
            let actors: Vec<_> = fields.filter_map(participant_name).collect();
            for name in &actors {
                self.use_actor(name);
            }
            self.comment(None);
            let at = self.model.sequence.messages.len();
            self.model.markers.insert(at, Marker::Reference(actors));
            self.message(LineType::Autonumber, None, None, label);
            return Ok(true);
        }
        if let Some(rest) = keyword(text, "@return").or_else(|| keyword(text, "@reply")) {
            let payload = if rest.is_empty() {
                let next = self
                    .text()
                    .ok_or_else(|| self.err("expected a message after the reply annotation"))?;
                self.at += 1;
                next
            } else {
                rest
            };
            return self.reply(payload, ctx, line);
        }
        if let Some(rest) = keyword(text, "return") {
            return self.reply(rest, ctx, line);
        }
        if let Some((from, to, label, reply)) = async_parts(text, ctx) {
            let kind = if reply {
                LineType::DottedOpen
            } else {
                LineType::SolidOpen
            };
            self.arrow(kind, &from, &to, label);
            return Ok(true);
        }
        let (assignee, call) = assignment(text);
        if let Some(rest) = keyword(call, "new") {
            let (name, args) = if let Some((name, args)) = split_once_outside(rest, "(") {
                let args = args
                    .strip_suffix(')')
                    .filter(|args| balanced_arguments(args))
                    .ok_or_else(|| syntax(line, "unbalanced constructor arguments"))?;
                (name, args)
            } else {
                (rest, "")
            };
            let ctor = participant_name(name)
                .ok_or_else(|| syntax(line, "expected a name after `new`"))?;
            let target = assignee.map_or(ctor.clone(), |a| format!("{a}:{ctor}"));
            let args = normalize_parameters(args);
            let signature = if args.is_empty() {
                "«create»".to_string()
            } else {
                format!("«{args}»")
            };
            return self.call(ctx.sender, &target, &signature, assignee, true, depth);
        }
        let call = call
            .strip_prefix("await")
            .filter(|rest| rest.starts_with(char::is_whitespace))
            .map_or(call, str::trim_start);
        if let Some((from, to, label)) = sync_parts(call, ctx.sender) {
            return self.call(&from, &to, &label, assignee, false, depth);
        }
        Err(syntax(line, format!("invalid ZenUML statement `{text}`")))
    }

    fn reply(&mut self, rest: &str, ctx: Context<'_>, line: usize) -> Result<bool> {
        if let Some((from, to, label, _)) = async_parts(rest, ctx) {
            self.arrow(LineType::DottedOpen, &from, &to, label);
        } else if let Some(caller) = ctx.caller {
            self.arrow(LineType::DottedOpen, ctx.sender, caller, unquote(rest));
        } else if rest.starts_with("->") {
            return Err(syntax(line, "expected a reply endpoint"));
        } else {
            self.pending.clear();
        }
        Ok(true)
    }

    fn call(
        &mut self,
        from: &str,
        to: &str,
        signature: &str,
        assignee: Option<&str>,
        create: bool,
        depth: usize,
    ) -> Result<bool> {
        self.use_actor(from);
        self.use_actor(to);
        self.comment(Some(from));
        if create && self.created.insert(to.to_string()) {
            let index = self.model.sequence.messages.len();
            self.model.sequence.created.push((to.to_string(), index));
        }
        self.message(
            if create {
                LineType::SolidOpen
            } else {
                LineType::SolidPoint
            },
            Some(from),
            Some(to),
            signature,
        );
        self.message(LineType::ActiveStart, Some(to), None, "");
        if matches!(
            self.tokens.get(self.next_non_comment()).map(|t| &t.piece),
            Some(Piece::Open)
        ) {
            self.block(
                Context {
                    sender: to,
                    caller: Some(from),
                },
                depth,
                false,
            )?;
        }
        if let Some(assignee) = assignee.filter(|_| create || from != to) {
            self.arrow(LineType::DottedOpen, to, from, assignee);
        }
        self.message(LineType::ActiveEnd, Some(to), None, "");
        Ok(true)
    }

    fn open(&mut self) -> Result<()> {
        self.at = self.next_non_comment();
        if matches!(
            self.tokens.get(self.at).map(|t| &t.piece),
            Some(Piece::Open)
        ) {
            self.at += 1;
            Ok(())
        } else {
            Err(self.err("expected an opening brace"))
        }
    }

    fn block(&mut self, ctx: Context<'_>, depth: usize, parallel: bool) -> Result<()> {
        if depth >= MAX_NESTING {
            return Err(self.err("ZenUML nesting limit exceeded"));
        }
        self.open()?;
        let mut has_statement = false;
        while let Some(token) = self.tokens.get(self.at) {
            if matches!(token.piece, Piece::Close) {
                self.at += 1;
                self.pending.clear();
                return Ok(());
            }
            if parallel && has_statement && matches!(token.piece, Piece::Text(_)) {
                self.message(LineType::ParAnd, None, None, "");
            }
            has_statement |= self.statement(ctx, depth + 1)?;
        }
        Err(self.err("unclosed ZenUML block"))
    }

    fn branches(&mut self, ctx: Context<'_>, depth: usize, kind: LineType) -> Result<()> {
        let mut terminal = false;
        loop {
            let next = self.next_non_comment();
            let Some(Token {
                piece: Piece::Text(text),
                line,
            }) = self.tokens.get(next)
            else {
                break;
            };
            let (section, caption) = match kind {
                LineType::AltStart if !terminal => {
                    let Some(rest) = keyword(text, "else") else {
                        break;
                    };
                    let inner = keyword(rest, "if");
                    terminal = inner.is_none();
                    let condition = condition(inner.unwrap_or(rest))
                        .ok_or_else(|| syntax(*line, "expected an else condition"))?;
                    (
                        LineType::AltElse,
                        if terminal {
                            "else".to_string()
                        } else {
                            condition.to_string()
                        },
                    )
                }
                LineType::BreakStart if !terminal => {
                    if let Some(rest) = keyword(text, "catch") {
                        let detail = condition(rest)
                            .ok_or_else(|| syntax(*line, "invalid catch condition"))?;
                        let label = if detail.is_empty() {
                            "catch".to_string()
                        } else {
                            format!("catch {detail}")
                        };
                        (LineType::CriticalOption, label)
                    } else if *text == "finally" {
                        terminal = true;
                        (LineType::CriticalOption, "finally".to_string())
                    } else {
                        break;
                    }
                }
                _ => break,
            };
            self.at = next + 1;
            self.message(section, None, None, &caption);
            self.block(ctx, depth, false)?;
        }
        Ok(())
    }

    fn arrow(&mut self, kind: LineType, from: &str, to: &str, label: &str) {
        self.use_actor(from);
        self.use_actor(to);
        self.comment(Some(from));
        self.message(kind, Some(from), Some(to), label);
    }

    fn comment(&mut self, from: Option<&str>) {
        if !self.pending.is_empty() {
            let text = std::mem::take(&mut self.pending).join("\n");
            self.message(LineType::Note, from, from, &text);
        }
    }

    fn message(&mut self, kind: LineType, from: Option<&str>, to: Option<&str>, text: &str) {
        self.model.sequence.messages.push(Message {
            kind,
            from: from.map(str::to_string),
            to: to.map(str::to_string),
            text: text.to_string(),
            wrap: false,
            activate: false,
            placement: (kind == LineType::Note).then_some(Placement::Over),
            central: None,
            autonumber: None,
        });
    }

    fn next_non_comment(&self) -> usize {
        self.at
            + self.tokens[self.at..]
                .iter()
                .take_while(|token| matches!(token.piece, Piece::Comment(_)))
                .count()
    }

    fn text(&self) -> Option<&'a str> {
        match self.tokens.get(self.at)?.piece {
            Piece::Text(text) => Some(text),
            _ => None,
        }
    }

    fn err(&self, message: &str) -> Error {
        let line = self
            .tokens
            .get(self.at)
            .or_else(|| self.tokens.last())
            .map_or(1, |t| t.line);
        syntax(line, message)
    }
}

struct Declaration {
    id: String,
    label: String,
    details: ParticipantDetails,
}

fn declaration(mut text: &str) -> Option<Declaration> {
    let mut details = ParticipantDetails::default();
    if let Some(rest) = text.strip_prefix('@') {
        let split = rest.find(char::is_whitespace)?;
        let name = &rest[..split];
        if name.is_empty() || !name.chars().all(char::is_alphanumeric) {
            return None;
        }
        details.annotation = Some(name.to_string());
        text = rest[split..].trim_start();
    }
    if let Some(rest) = text.strip_prefix("<<") {
        let (stereotype, rest) = rest.split_once(">>")?;
        details.stereotype = Some(unquote(stereotype.trim()).to_string());
        text = rest.trim_start();
    }
    if let Some(rest) = text.strip_prefix('[') {
        let (emoji, rest) = rest.split_once(']')?;
        details.emoji = Some(emoji.to_string());
        text = rest.trim_start();
    }
    if let Some((name, color)) = split_once_outside(text, " #") {
        if matches!(color.len(), 3 | 4 | 6 | 8) && color.bytes().all(|c| c.is_ascii_hexdigit()) {
            details.color = Some(format!("#{color}"));
            text = name.trim_end();
        }
    }
    let (name, label) = split_once_outside(text, " as ")
        .map_or((text, None), |(name, label)| (name, Some(label.trim())));
    let name = name.trim_end();
    let width = |text: &str| text.bytes().all(|c| c.is_ascii_digit());
    let name = name
        .rsplit_once(char::is_whitespace)
        .filter(|(_, value)| !value.is_empty() && width(value))
        .or_else(|| {
            name.strip_suffix(']')?
                .rsplit_once('[')
                .filter(|(_, value)| width(value))
        })
        .map_or(name, |(participant, _)| participant.trim_end());
    let id = participant_name(name)?;
    let label = label.map(unquote).unwrap_or(&id).to_string();
    Some(Declaration { id, label, details })
}

fn participant_name(text: &str) -> Option<String> {
    let text = text.trim();
    let bare = unquote(text);
    if bare != text {
        return (!bare.is_empty()).then(|| bare.to_string());
    }
    if text.is_empty()
        || matches!(
            text,
            "if" | "else"
                | "while"
                | "for"
                | "forEach"
                | "foreach"
                | "loop"
                | "par"
                | "opt"
                | "critical"
                | "section"
                | "try"
                | "catch"
                | "finally"
                | "return"
                | "new"
                | "ref"
                | "title"
        )
    {
        return None;
    }
    text.chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
        .then(|| text.to_string())
}

fn unquote(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| text.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(text)
}

fn keyword<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let tail = text.strip_prefix(word)?;
    (tail.is_empty()
        || tail.starts_with('(')
        || tail.starts_with(':')
        || tail.starts_with(char::is_whitespace))
    .then(|| tail.trim_start())
}

fn condition(rest: &str) -> Option<&str> {
    if rest.is_empty() {
        Some("")
    } else {
        Some(rest.strip_prefix('(')?.strip_suffix(')')?.trim())
    }
}

fn assignment(text: &str) -> (Option<&str>, &str) {
    if let Some((left, right)) = split_once_outside(text, "=") {
        if let Some(id) = left.split_whitespace().last() {
            if !right.starts_with('=') && participant_name(id).is_some() {
                return (Some(unquote(id)), right.trim_start());
            }
        }
    }
    (None, text)
}

fn async_parts<'a>(text: &'a str, ctx: Context<'_>) -> Option<(String, String, &'a str, bool)> {
    let (head, label) = split_once_outside(text, ":")
        .map_or((text, None), |(head, label)| (head, Some(label.trim())));
    let dashed = split_once_outside(head, "-->");
    let explicit = dashed.or_else(|| split_once_outside(head, "->"));
    if explicit.is_none() && label.is_none() {
        return None;
    }
    let (from, to) = match explicit {
        Some((from, to)) if dashed.is_some() && to.trim().is_empty() && label.is_none() => {
            (participant_name(from)?, ctx.caller?.to_string())
        }
        Some((from, to)) => (participant_name(from)?, participant_name(to)?),
        None => (ctx.sender.to_string(), participant_name(head)?),
    };
    Some((
        from,
        to,
        unquote(label.unwrap_or_default()),
        dashed.is_some(),
    ))
}

fn sync_parts(text: &str, sender: &str) -> Option<(String, String, String)> {
    let explicit = split_once_outside(text, "->");
    let (from, call) = explicit.map_or_else(
        || (Some(sender.to_string()), text),
        |(from, call)| (participant_name(from), call.trim()),
    );
    let (to, call) = split_once_outside(call, ".").map_or_else(
        || (Some(sender.to_string()), call),
        |(to, call)| (participant_name(to), call.trim()),
    );
    if explicit.is_some() && !text.contains('.') {
        return None;
    }
    let mut signature = Vec::new();
    for part in split_outside(call, '.') {
        let part = part.trim();
        let formatted = if let Some((name, args)) = part.split_once('(') {
            participant_name(name)?;
            let args = args.strip_suffix(')')?;
            format!("{}({})", name.trim(), normalize_parameters(args))
        } else {
            if signature.is_empty() && call == text && sender == STARTER {
                return None;
            }
            participant_name(part)?
        };
        signature.push(formatted);
    }
    Some((from?, to?, signature.join(".")))
}

fn balanced_arguments(input: &str) -> bool {
    let mut scan = Scan::default();
    for ch in input.chars() {
        if scan.quote.is_none() && matches!(ch, ')' | ']') && scan.brackets.last() != Some(&ch) {
            return false;
        }
        scan.push(ch);
    }
    scan.top()
}

fn normalize_parameters(input: &str) -> String {
    split_outside(input, ',')
        .into_iter()
        .map(str::trim)
        .map(|s| match split_once_outside(s, "=") {
            Some((left, right))
                if !right.starts_with('=') && !left.ends_with(&['!', '>', '<'][..]) =>
            {
                format!("{}={}", left.trim_end(), right.trim_start())
            }
            _ => s.to_string(),
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Default)]
struct Scan {
    quote: Option<char>,
    escape: bool,
    brackets: Vec<char>,
}

impl Scan {
    fn top(&self) -> bool {
        self.quote.is_none() && self.brackets.is_empty()
    }

    fn push(&mut self, c: char) {
        if let Some(q) = self.quote {
            if self.escape {
                self.escape = false;
            } else if c == '\\' {
                self.escape = true;
            } else if c == q {
                self.quote = None;
            }
        } else if matches!(c, '"' | '\'') {
            self.quote = Some(c);
        } else if self.brackets.last() == Some(&c) {
            self.brackets.pop();
        } else if let Some(close) = match c {
            '(' => Some(')'),
            '[' => Some(']'),
            _ => None,
        } {
            self.brackets.push(close);
        }
    }
}

fn split_once_outside<'a>(text: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let mut scan = Scan::default();
    for (i, ch) in text.char_indices() {
        if scan.top() && text[i..].starts_with(needle) {
            return Some((&text[..i], &text[i + needle.len()..]));
        }
        scan.push(ch);
    }
    None
}

fn split_outside(text: &str, needle: char) -> Vec<&str> {
    let mut scan = Scan::default();
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, ch) in text.char_indices() {
        if scan.top() && ch == needle {
            parts.push(&text[start..i]);
            start = i + ch.len_utf8();
        }
        scan.push(ch);
    }
    parts.push(&text[start..]);
    parts
}

fn tokenize<'a>(input: &'a str, mut line: usize, tokens: &mut Vec<Token<'a>>) {
    fn push<'a>(tokens: &mut Vec<Token<'a>>, text: &'a str, line: usize) {
        let text = text.trim();
        if !text.is_empty() {
            tokens.push(Token {
                piece: Piece::Text(text),
                line,
            });
        }
    }
    fn is_title(text: &str) -> bool {
        let text = text.trim_start_matches(|c: char| c != '\n' && c.is_whitespace());
        keyword(text, "title").is_some()
    }

    let mut scan = Scan::default();
    let mut start = 0;
    let mut start_line = line;
    let mut verbatim = is_title(input);
    let mut comment = None;
    for (i, ch) in input.char_indices() {
        if ch == '\n' {
            if let Some(at) = comment.take() {
                tokens.push(Token {
                    piece: Piece::Comment(input[at..i].trim()),
                    line,
                });
            } else if scan.top() || verbatim {
                push(tokens, &input[start..i], start_line);
            } else {
                line += 1;
                continue;
            }
            start = i + 1;
            line += 1;
            start_line = line;
            verbatim = is_title(&input[start..]);
            continue;
        }
        if comment.is_some() || verbatim {
            continue;
        }
        if scan.top() {
            if ch == '/' && input[i..].starts_with("//") {
                push(tokens, &input[start..i], start_line);
                comment = Some(i + 2);
                continue;
            }
            if ch == ':' {
                verbatim = true;
                continue;
            }
            if matches!(ch, ';' | '{' | '}') {
                push(tokens, &input[start..i], start_line);
                start = i + 1;
                start_line = line;
                verbatim = is_title(&input[start..]);
                let piece = match ch {
                    '{' => Piece::Open,
                    '}' => Piece::Close,
                    _ => continue,
                };
                tokens.push(Token { piece, line });
                continue;
            }
        }
        scan.push(ch);
    }
    if let Some(at) = comment {
        tokens.push(Token {
            piece: Piece::Comment(input[at..].trim()),
            line,
        });
    } else {
        push(tokens, &input[start..], start_line);
    }
}
