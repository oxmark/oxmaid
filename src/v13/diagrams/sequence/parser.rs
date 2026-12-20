//! The sequence parser: `src/parser/parser.ts` (recursive descent over the lexer's tokens,
//! v12's `sequenceDiagram.jison` rule by rule), `src/parser/rules.ts` and the model builder
//! `src/parser/builder.ts` (v12's `SequenceDB.apply`).
//!
//! Mermaid 13 reports every error and carries on; any error rejects the diagram, so this port
//! stops at the first one. Warnings are dropped. AST ids are kept: they are drawn
//! (`data-ast`).

use std::collections::HashMap;

use super::lexer::{lex, Token, T};
use super::normalise::{message_text, parse_box_data, parse_message, participant_data, Wrapped};
use super::view::View;
use super::{
    Central, Fragment, FragmentKind, Message, Note, Participant, ParticipantKind, Placement,
    Section, SeqBox, SeqRect, SequenceModel, Statement,
};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::js_trim;
use crate::Result;

/// `idEscaper()`: `%`, `>`, `@` and `#` percent-encoded.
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

/// Why the parse stopped.
enum Stop {
    Syntax(String),
    Limit(String),
}

type R<T> = std::result::Result<T, Stop>;

fn syntax<T>(at: usize, msg: &str) -> R<T> {
    let _ = at;
    Err(Stop::Syntax(msg.to_string()))
}

fn is_newline(k: T) -> bool {
    matches!(k, T::Newline | T::Semi | T::AliasEnd | T::Eof)
}

fn fragment_of(k: T) -> Option<FragmentKind> {
    Some(match k {
        T::Loop => FragmentKind::Loop,
        T::Alt => FragmentKind::Alt,
        T::Opt => FragmentKind::Opt,
        T::Par => FragmentKind::Par,
        T::ParOver => FragmentKind::ParOver,
        T::Critical => FragmentKind::Critical,
        T::Break => FragmentKind::Break,
        _ => return None,
    })
}

/// `SECTION_OF`: the section keyword each fragment takes.
fn section_of(f: FragmentKind) -> Option<T> {
    match f {
        FragmentKind::Alt => Some(T::Else),
        FragmentKind::Par | FragmentKind::ParOver => Some(T::And),
        FragmentKind::Critical => Some(T::OptionKw),
        _ => None,
    }
}

/// An open block of the parser: a fragment, a `rect` or a `box`.
struct Frame {
    keyword: T,
    fragment: Option<FragmentKind>,
}

/// An open block of the builder's statement lists.
enum Open {
    Fragment(Fragment),
    Rect(SeqRect),
}

/// The model builder (`SequenceBuilder`).
struct Builder {
    participants: Vec<Participant>,
    by_id: HashMap<String, usize>,
    boxes: Vec<SeqBox>,
    root: Vec<Statement>,
    open: Vec<Open>,
    current_box: Option<usize>,
    last_created: Option<String>,
    last_destroyed: Option<String>,
    active: HashMap<String, usize>,
    messages: usize,
    notes: usize,
    fragments: usize,
    max_nodes: usize,
    max_edges: usize,
    title: Option<String>,
    acc_title: String,
    acc_descr: String,
}

/// A participant statement's parts (`DeclareParts`).
struct Parts {
    id: String,
    ast: String,
    kind: Option<ParticipantKind>,
    description: Option<Wrapped>,
    data_type: Option<ParticipantKind>,
    data_alias: Option<String>,
}

impl Builder {
    fn list(&mut self) -> &mut Vec<Statement> {
        match self.open.last_mut() {
            // A fragment opens with its first section.
            Some(Open::Fragment(f)) => match f.sections.last_mut() {
                Some(s) => &mut s.statements,
                None => &mut self.root,
            },
            Some(Open::Rect(r)) => &mut r.statements,
            None => &mut self.root,
        }
    }

    fn mention(&mut self, id: &str, ast: String, at: usize) -> R<()> {
        self.add(
            Parts {
                id: id.to_string(),
                ast,
                kind: None,
                description: None,
                data_type: None,
                data_alias: None,
            },
            at,
        )
        .map(|_| ())
    }

    fn description(parts: &Parts) -> Option<Wrapped> {
        let d = parts.description.clone();
        let Some(alias) = &parts.data_alias else {
            return d;
        };
        if d.as_ref().is_some_and(|d| d.text != parts.id) {
            return d;
        }
        Some(Wrapped {
            text: alias.clone(),
            wrap: d.and_then(|d| d.wrap),
        })
    }

    fn add(&mut self, parts: Parts, at: usize) -> R<usize> {
        let kind = parts.data_type.or(parts.kind);
        let mut description = Self::description(&parts);
        let old = self.by_id.get(&parts.id).copied();
        // `boxOf`.
        let box_index = match old {
            None => self.current_box,
            Some(o) => {
                let ob = self.participants[o].boxed;
                if let (Some(cur), Some(ob)) = (self.current_box, ob) {
                    if ob != cur {
                        return syntax(at, "a participant can be in one box only");
                    }
                }
                ob.or(self.current_box)
            }
        };
        if let Some(o) = old {
            self.participants[o].boxed = box_index;
            if description.is_none() {
                return Ok(o);
            }
        }
        if kind.is_none() {
            description = None;
        }
        let index = match old {
            Some(o) => o,
            None => {
                self.participants.push(Participant {
                    id: parts.id.clone(),
                    ast: parts.ast,
                    label: parts.id.clone(),
                    kind: ParticipantKind::Participant,
                    wrap: None,
                    boxed: None,
                    created_by: None,
                    destroyed_by: None,
                });
                self.participants.len() - 1
            }
        };
        let p = &mut self.participants[index];
        p.label = description
            .as_ref()
            .map_or_else(|| parts.id.clone(), |d| d.text.clone());
        p.kind = kind.unwrap_or(ParticipantKind::Participant);
        p.wrap = description.and_then(|d| d.wrap);
        p.boxed = box_index;
        if old.is_none() {
            self.by_id.insert(parts.id.clone(), index);
            if self.participants.len() > self.max_nodes {
                return Err(Stop::Limit(format!(
                    "The diagram has more than {} participants, the limit.",
                    self.max_nodes
                )));
            }
        }
        if let Some(b) = self.current_box {
            self.boxes[b].participants.push(parts.id);
        }
        Ok(index)
    }

    fn message(&mut self, m: Message, at: usize) -> R<()> {
        if let Some(created) = self.last_created.take() {
            if m.to == created {
                if let Some(&i) = self.by_id.get(&created) {
                    self.participants[i].created_by = Some(m.ast.clone());
                }
            } else {
                return syntax(at, "the next message must go to the created participant");
            }
        } else if let Some(destroyed) = self.last_destroyed.take() {
            if m.to == destroyed || m.from == destroyed {
                if let Some(&i) = self.by_id.get(&destroyed) {
                    self.participants[i].destroyed_by = Some(m.ast.clone());
                }
            } else {
                return syntax(
                    at,
                    "the next message must come from or go to the destroyed one",
                );
            }
        }
        self.list().push(Statement::Message(m));
        self.messages += 1;
        if self.messages > self.max_edges {
            return Err(Stop::Limit(format!(
                "The diagram has more than {} messages, the limit.",
                self.max_edges
            )));
        }
        Ok(())
    }

    fn activate(&mut self, id: &str) {
        *self.active.entry(id.to_string()).or_insert(0) += 1;
    }

    fn deactivate(&mut self, id: &str, at: usize) -> R<()> {
        match self.active.get_mut(id) {
            Some(n) if *n >= 1 => {
                *n -= 1;
                Ok(())
            }
            _ => syntax(at, "the participant is not active here"),
        }
    }

    fn close(&mut self) {
        let Some(open) = self.open.pop() else { return };
        let s = match open {
            Open::Fragment(f) => Statement::Fragment(f),
            Open::Rect(r) => Statement::Rect(r),
        };
        self.list().push(s);
    }
}

/// One parse.
struct Parser<'a> {
    view: &'a View,
    tokens: Vec<Token>,
    i: usize,
    db: Builder,
    frames: Vec<Frame>,
    max_depth: usize,
    mentions: HashMap<String, usize>,
    pairs: HashMap<String, usize>,
    fragment_count: HashMap<&'static str, usize>,
    statements: HashMap<&'static str, usize>,
}

impl Parser<'_> {
    fn kind_at(&self, j: usize) -> T {
        self.tokens.get(j).map_or(T::End, |t| t.kind)
    }

    fn kind(&self) -> T {
        self.kind_at(self.i)
    }

    fn at(&self) -> usize {
        self.tokens
            .get(self.i)
            .map_or(self.view.raw.len(), |t| t.start)
    }

    fn raw(&self, j: usize) -> String {
        let t = &self.tokens[j];
        self.view.cook(t.start, t.end)
    }

    fn fail<T2>(&self) -> R<T2> {
        syntax(self.at(), "unexpected token")
    }

    fn expect(&mut self, ok: impl Fn(T) -> bool) -> R<usize> {
        if !ok(self.kind()) {
            return self.fail();
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn separator(&mut self) -> R<()> {
        if !is_newline(self.kind()) {
            return self.fail();
        }
        self.i += 1;
        Ok(())
    }

    /// `<kind>:<n>`.
    fn statement_id(&mut self, kind: &'static str) -> String {
        let n = self.statements.entry(kind).or_insert(0);
        *n += 1;
        format!("{kind}:{n}")
    }

    fn participant_ast(&mut self, name: &str) -> String {
        let n = self.mentions.entry(name.to_string()).or_insert(0);
        *n += 1;
        let id = format!("p:{}", esc(name));
        if *n == 1 {
            id
        } else {
            format!("{id}@{n}")
        }
    }

    /// A participant id token (`ACTOR`, or the `link` keyword where allowed).
    fn actor(&mut self, link: bool) -> R<String> {
        let j = self.expect(|k| k == T::Actor || (link && k == T::Link))?;
        Ok(self.raw(j))
    }

    /// A participant mentioned by a message, note or menu statement: v12 adds it.
    fn reference(&mut self, name: &str, at: usize) -> R<()> {
        let id = self.participant_ast(name);
        self.db.mention(name, id, at)
    }

    fn participant_statement(&mut self, create: bool) -> R<()> {
        let kw = self.kind();
        let at = self.at();
        self.expect(|k| matches!(k, T::Participant | T::ParticipantActor | T::Destroy))?;
        let name = self.actor(kw == T::Destroy)?;
        let mut data: Option<String> = None;
        let mut alias: Option<String> = None;
        if kw != T::Destroy {
            if self.kind() == T::ConfigStart {
                self.i += 1;
                let content = self.expect(|k| k == T::ConfigContent)?;
                self.expect(|k| k == T::ConfigEnd)?;
                data = Some(js_trim(&self.raw(content)).to_string());
            }
            if self.kind() == T::As {
                self.i += 1;
                let rest = self.expect(|k| k == T::RestOfLine)?;
                alias = Some(self.raw(rest));
            }
        }
        self.separator()?;
        let adds = kw != T::Destroy || create;
        let id = if adds {
            self.participant_ast(&name)
        } else {
            self.statement_id("st")
        };
        if kw == T::Destroy && !create {
            self.db.last_destroyed = Some(name);
            return Ok(());
        }
        let mut parts = Parts {
            id: name.clone(),
            ast: id,
            kind: match kw {
                T::Participant => Some(ParticipantKind::Participant),
                T::ParticipantActor => Some(ParticipantKind::Actor),
                _ => None,
            },
            description: alias.as_deref().map(parse_message),
            data_type: None,
            data_alias: None,
        };
        if let Some(text) = data {
            let d = participant_data(&text)
                .or_else(|()| syntax(at, "The participant data is not valid YAML"))?;
            parts.data_type = d.kind;
            parts.data_alias = d.alias;
        }
        if create {
            if self.db.by_id.contains_key(&name) {
                return syntax(at, "the created participant already exists");
            }
            self.db.last_created = Some(name);
        }
        self.db.add(parts, at)?;
        Ok(())
    }

    /// A message: `A->>B: text`, with `+`, `-` or `()` around the arrow.
    fn signal(&mut self) -> R<()> {
        let at = self.at();
        let from = self.actor(true)?;
        let mut central = None;
        let mut activation = None;
        if self.kind() == T::Parens {
            self.i += 1;
            central = Some(Central::From);
        }
        let arrow_tok = self.expect(|k| matches!(k, T::Arrow(_)))?;
        let k = self.kind();
        if k == T::Parens {
            self.i += 1;
            central = Some(if central.is_some() {
                Central::Both
            } else {
                Central::To
            });
        } else if central.is_none() && (k == T::Plus || k == T::Minus) {
            self.i += 1;
            activation = Some(k == T::Plus);
        }
        let to = self.actor(true)?;
        let txt = self.expect(|k| k == T::Txt)?;
        self.separator()?;
        self.reference(&from, at)?;
        self.reference(&to, at)?;
        let pair = format!("{}>{}", esc(&from), esc(&to));
        let n = self.pairs.entry(pair.clone()).or_insert(0);
        *n += 1;
        let ast = if *n == 1 {
            format!("m:{pair}")
        } else {
            format!("m:{pair}#{n}")
        };
        let text = message_text(&self.raw(txt));
        let T::Arrow(arrow) = self.kind_at(arrow_tok) else {
            return self.fail();
        };
        let m = Message {
            ast,
            from: from.clone(),
            to: to.clone(),
            text: text.text,
            wrap: text.wrap,
            arrow,
            activation,
            central,
            index: self.db.messages,
        };
        self.db.message(m, at)?;
        match activation {
            Some(true) => self.db.activate(&to),
            Some(false) => self.db.deactivate(&from, at)?,
            None => {}
        }
        Ok(())
    }

    fn note(&mut self) -> R<()> {
        let at = self.at();
        self.i += 1;
        let place = self.expect(|k| matches!(k, T::LeftOf | T::RightOf | T::Over))?;
        let placement = match self.kind_at(place) {
            T::LeftOf => Placement::Left,
            T::RightOf => Placement::Right,
            _ => Placement::Over,
        };
        let mut names = vec![self.actor(true)?];
        if placement == Placement::Over && self.kind() == T::Comma {
            self.i += 1;
            names.push(self.actor(true)?);
        }
        let txt = self.expect(|k| k == T::Txt)?;
        self.separator()?;
        for n in &names {
            self.reference(n, at)?;
        }
        let ast = self.statement_id("note");
        let text = message_text(&self.raw(txt));
        let note = Note {
            ast,
            placement,
            participants: names,
            text: text.text,
            wrap: text.wrap,
            index: self.db.notes,
        };
        self.db.notes += 1;
        self.db.list().push(Statement::Note(note));
        Ok(())
    }

    /// `links`, `link`, `properties`, `details`: the participant is mentioned; the menu itself
    /// is for the interactions plugin.
    fn menu(&mut self) -> R<()> {
        let at = self.at();
        self.i += 1;
        let name = self.actor(true)?;
        self.expect(|k| k == T::Txt)?;
        self.separator()?;
        self.reference(&name, at)?;
        self.statement_id("st");
        Ok(())
    }

    fn activation(&mut self) -> R<()> {
        let at = self.at();
        let active = self.kind() == T::Activate;
        self.i += 1;
        let name = self.actor(true)?;
        self.separator()?;
        let ast = self.statement_id("st");
        if active {
            self.db.activate(&name);
        } else {
            self.db.deactivate(&name, at)?;
        }
        self.db.list().push(Statement::Activation {
            ast,
            participant: name,
            active,
        });
        Ok(())
    }

    fn autonumber(&mut self) -> R<()> {
        self.i += 1;
        let mut start = None;
        let mut step = None;
        let mut visible = true;
        if self.kind() == T::Off {
            self.i += 1;
            visible = false;
        } else if self.kind() == T::Num {
            start = Some(self.raw(self.i).parse::<f64>().unwrap_or(f64::NAN));
            self.i += 1;
            step = Some(1.0);
            if self.kind() == T::Num {
                step = Some(self.raw(self.i).parse::<f64>().unwrap_or(f64::NAN));
                self.i += 1;
            }
        }
        self.separator()?;
        self.statement_id("st");
        self.db.list().push(Statement::Autonumber {
            start,
            step,
            visible,
        });
        Ok(())
    }

    /// `title …`, `title: …`, `accTitle: …`, `accDescr: …`, `accDescr { … }`.
    fn text(&mut self) -> R<()> {
        let k = self.kind();
        let from = self.i;
        match k {
            T::Title | T::LegacyTitle => {
                self.i += 1;
                let raw = self.raw(from);
                let skip = if k == T::Title { 5 } else { 6 };
                let mut rest = raw[skip..].chars();
                rest.next();
                self.db.title = Some(rest.as_str().to_string());
            }
            T::AccTitle => {
                self.i += 1;
                let last = self.expect(|k| k == T::AccTitleValue)?;
                self.db.acc_title = js_trim(&self.raw(last)).to_string();
            }
            T::AccDescr => {
                self.i += 1;
                let last = self.expect(|k| k == T::AccDescrValue)?;
                self.db.acc_descr = collapse_indents(js_trim(&self.raw(last)));
            }
            _ => {
                self.i += 1;
                self.db.acc_descr = collapse_indents(js_trim(&self.raw(from)));
            }
        }
        self.statement_id("st");
        Ok(())
    }

    fn statement(&mut self) -> R<()> {
        let k = self.kind();
        match k {
            T::Participant | T::ParticipantActor | T::Destroy => self.participant_statement(false),
            T::Create => {
                self.i += 1;
                if !matches!(
                    self.kind(),
                    T::Participant | T::ParticipantActor | T::Destroy
                ) {
                    return self.fail();
                }
                self.participant_statement(true)
            }
            T::Actor => self.signal(),
            T::Link if matches!(self.kind_at(self.i + 1), T::Arrow(_) | T::Parens) => self.signal(),
            T::Note => self.note(),
            T::Links | T::Link | T::Properties | T::Details => self.menu(),
            T::Activate | T::Deactivate => self.activation(),
            T::Autonumber => self.autonumber(),
            T::Title | T::LegacyTitle | T::AccTitle | T::AccDescr | T::AccDescrMultilineValue => {
                self.text()
            }
            T::Rect | T::Box => self.open(),
            _ if fragment_of(k).is_some() => self.open(),
            _ => self.fail(),
        }
    }

    /// A block keyword and its text: opens a frame.
    fn open(&mut self) -> R<()> {
        let at = self.at();
        let k = self.kind();
        self.i += 1;
        let rest = self.expect(|k| k == T::RestOfLine)?;
        let text = self.raw(rest);
        let fragment = fragment_of(k);
        if let Some(f) = fragment {
            let n = self.fragment_count.entry(f.name()).or_insert(0);
            *n += 1;
            let ast = format!("f:{}#{}", f.name(), n);
            let label = parse_message(&text);
            let index = self.db.fragments;
            self.db.fragments += 1;
            self.db.open.push(Open::Fragment(Fragment {
                ast,
                fragment: f,
                sections: vec![Section {
                    ast: None,
                    label: label.text,
                    wrap: label.wrap,
                    statements: Vec::new(),
                }],
                index,
            }));
        } else if k == T::Rect {
            let color = parse_message(&text).text;
            let ast = self.statement_id("st");
            self.db.open.push(Open::Rect(SeqRect {
                ast,
                color,
                statements: Vec::new(),
            }));
        } else {
            let data = parse_box_data(&text);
            let ast = self.statement_id("box");
            self.db.boxes.push(SeqBox {
                ast,
                label: data.text.unwrap_or_default(),
                color: data.color,
                wrap: data.wrap,
                participants: Vec::new(),
            });
            self.db.current_box = Some(self.db.boxes.len() - 1);
        }
        self.frames.push(Frame {
            keyword: k,
            fragment,
        });
        if self.frames.len() == self.max_depth + 1 {
            return Err(Stop::Limit(format!(
                "Blocks are nested {} deep here, over the limit of {}.",
                self.frames.len(),
                self.max_depth
            )));
        }
        let _ = at;
        Ok(())
    }

    /// `else …`, `and …` or `option …` inside its fragment.
    fn section(&mut self) -> R<()> {
        let k = self.kind();
        let ok = self
            .frames
            .last()
            .and_then(|f| f.fragment)
            .and_then(section_of)
            == Some(k);
        if !ok {
            return syntax(self.at(), "unexpected section");
        }
        self.i += 1;
        let rest = self.expect(|k| k == T::RestOfLine)?;
        let label = parse_message(&self.raw(rest));
        let ast = self.statement_id("st");
        if let Some(Open::Fragment(f)) = self.db.open.last_mut() {
            f.sections.push(Section {
                ast: Some(ast),
                label: label.text,
                wrap: label.wrap,
                statements: Vec::new(),
            });
        }
        Ok(())
    }

    fn close(&mut self) -> R<()> {
        let Some(frame) = self.frames.pop() else {
            return syntax(self.at(), "Unexpected `end`: there is no open block");
        };
        self.i += 1;
        if frame.keyword == T::Box {
            self.db.current_box = None;
        } else {
            self.db.close();
        }
        Ok(())
    }

    fn header(&mut self) -> R<()> {
        while is_newline(self.kind()) {
            self.i += 1;
        }
        if self.kind() != T::Sd {
            return self.fail();
        }
        self.i += 1;
        self.statement_id("header");
        Ok(())
    }

    fn document(&mut self) -> R<()> {
        loop {
            let in_box = self.frames.last().is_some_and(|f| f.keyword == T::Box);
            let k = self.kind();
            if k == T::End {
                break;
            }
            if is_newline(k) || (k == T::Invalid && !in_box) {
                self.i += 1;
            } else if k == T::EndKw {
                self.close()?;
            } else if in_box {
                if !matches!(k, T::Participant | T::ParticipantActor | T::Destroy) {
                    return syntax(self.at(), "Unclosed `box`");
                }
                self.participant_statement(false)?;
            } else if matches!(k, T::Else | T::And | T::OptionKw) {
                self.section()?;
            } else {
                self.statement()?;
            }
        }
        if !self.frames.is_empty() {
            return syntax(self.view.raw.len(), "Unclosed block: it has no `end`");
        }
        Ok(())
    }
}

/// `.replace(/\n\s+/g, '\n')`.
fn collapse_indents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n'
            && chars
                .peek()
                .is_some_and(|&d| crate::v13::core::preprocess::is_space(d))
        {
            while chars
                .peek()
                .is_some_and(|&d| crate::v13::core::preprocess::is_space(d))
            {
                chars.next();
            }
        }
    }
    out
}

/// `parseSequence`: the model of a sequence diagram, or the first error Mermaid 13 reports.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<SequenceModel> {
    let directives: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (d.range.start, d.range.end))
        .collect();
    let view = View::new(src, pre.body_start, &directives);
    let from = view.local(pre.body_start);
    let tokens =
        lex(&view, from).map_err(|_| syntax_error(src, pre.body_start, "Unexpected character"))?;
    let mut p = Parser {
        view: &view,
        tokens,
        i: 0,
        db: Builder {
            participants: Vec::new(),
            by_id: HashMap::new(),
            boxes: Vec::new(),
            root: Vec::new(),
            open: Vec::new(),
            current_box: None,
            last_created: None,
            last_destroyed: None,
            active: HashMap::new(),
            messages: 0,
            notes: 0,
            fragments: 0,
            max_nodes: limits.max_nodes,
            max_edges: limits.max_edges,
            title: None,
            acc_title: String::new(),
            acc_descr: String::new(),
        },
        frames: Vec::new(),
        max_depth: limits.max_depth,
        mentions: HashMap::new(),
        pairs: HashMap::new(),
        fragment_count: HashMap::new(),
        statements: HashMap::new(),
    };
    let run = p.header().and_then(|()| p.document());
    match run {
        Ok(()) => {}
        Err(Stop::Limit(m)) => return Err(limit_error(m)),
        Err(Stop::Syntax(m)) => return Err(syntax_error(src, pre.body_start, m)),
    }
    let mut db = p.db;
    // The front-matter title where the in-text `title` goes, when the text has none.
    if db.title.as_deref().is_none_or(str::is_empty) {
        if let Some(t) = pre.front_matter.as_ref().and_then(|f| f.title.clone()) {
            db.title = Some(t);
        }
    }
    Ok(SequenceModel {
        participants: db.participants,
        boxes: db.boxes,
        statements: db.root,
        title: db.title,
        acc_title: db.acc_title,
        acc_descr: db.acc_descr,
        messages: db.messages,
        notes: db.notes,
        fragments: db.fragments,
    })
}
