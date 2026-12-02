use std::collections::{BTreeMap, BTreeSet};

use super::{Attribute, Cardinality, Direction, Entity, Er, Relationship, Subgraph};
use crate::config::DiagramConfig;
use crate::source::{self, decode_entity_markers, Prepared};
use crate::{purify, Error, ErrorKind, Result};

/// Parses a Mermaid 12.3 Entity Relationship diagram.
pub fn parse(src: &str) -> Result<Er> {
    let parts = source::split(src);
    let config = DiagramConfig::from_source(parts.front_matter.as_deref(), &parts.directives, "er");
    let prepared = Prepared::new(src);
    let mut p = Parser {
        source: &prepared,
        pos: 0,
        chart: Er {
            title: config.title.as_deref().map(metadata),
            config,
            ..Er::default()
        },
        entities: BTreeMap::new(),
        groups: BTreeMap::new(),
        open_groups: Vec::new(),
        group_members: BTreeSet::new(),
    };
    p.space(true);
    if !p.keyword("erDiagram") {
        return Err(p.error("expected an erDiagram header"));
    }
    loop {
        p.space(true);
        if p.at_end() {
            break;
        }
        p.statement()?;
    }
    if !p.open_groups.is_empty() {
        return Err(p.error("expected `end` to close the subgraph"));
    }
    Ok(p.chart)
}

struct Parser<'a> {
    source: &'a Prepared,
    pos: usize,
    chart: Er,
    entities: BTreeMap<String, usize>,
    groups: BTreeMap<String, usize>,
    open_groups: Vec<Subgraph>,
    group_members: BTreeSet<String>,
}

impl Parser<'_> {
    fn current(&self) -> Option<char> {
        self.source.text.get(self.pos).copied()
    }

    fn at_end(&self) -> bool {
        self.pos == self.source.text.len()
    }

    fn prefix(&self, word: &str) -> bool {
        let mut chars = self.source.text[self.pos..].iter();
        word.chars()
            .all(|c| chars.next().is_some_and(|d| c.eq_ignore_ascii_case(d)))
    }

    fn keyword(&mut self, word: &str) -> bool {
        if self.prefix(word)
            && !self
                .source
                .text
                .get(self.pos + word.len())
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
        {
            self.pos += word.len();
            true
        } else {
            false
        }
    }

    fn space(&mut self, multiline: bool) {
        while self
            .current()
            .is_some_and(|c| matches!(c, ' ' | '\t' | '\r') || multiline && c.is_whitespace())
        {
            self.pos += 1;
        }
    }

    fn eat(&mut self, c: char) -> bool {
        self.space(false);
        if self.current() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<()> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(self.error(format!("expected `{c}`")))
        }
    }

    fn error(&self, message: impl Into<String>) -> Error {
        let (line, column) = self.source.line_col(self.pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn take(&mut self, accepts: impl Fn(char) -> bool) -> String {
        let start = self.pos;
        while self.current().is_some_and(&accepts) {
            self.pos += 1;
        }
        self.source.text[start..self.pos].iter().collect()
    }

    fn statement(&mut self) -> Result<()> {
        if let Some(title) = self.accessibility("accTitle", false)? {
            self.chart.acc_title = Some(title);
        } else if let Some(descr) = self.accessibility("accDescr", true)? {
            self.chart.acc_descr = Some(descr);
        } else if self.keyword("subgraph") {
            self.open_group()?;
        } else if self.keyword("end") {
            self.close_group()?;
        } else if self.keyword("style") {
            let targets = self.ids()?;
            let styles = self.styles()?;
            self.set_styles(targets, styles, false);
        } else if self.keyword("classDef") {
            let classes = self.ids()?;
            let styles = self.styles()?;
            for id in classes {
                self.chart
                    .class_defs
                    .entry(id)
                    .or_default()
                    .extend(styles.iter().cloned());
            }
        } else if self.keyword("class") {
            let targets = self.ids()?;
            let classes = self.ids()?;
            self.set_styles(targets, classes, true);
        } else if let Some(direction) = self.direction() {
            if let Some(group) = self.open_groups.last_mut() {
                group.direction = Some(direction);
            } else {
                self.chart.direction = direction;
            }
        } else {
            self.entity_statement()?;
        }
        Ok(())
    }

    fn accessibility(&mut self, keyword: &str, block: bool) -> Result<Option<String>> {
        let start = self.pos;
        if !self.keyword(keyword) {
            return Ok(None);
        }
        self.space(true);
        let delim = self.current();
        if delim == Some(':') || block && delim == Some('{') {
            self.pos += 1;
            self.space(true);
            let value = if delim == Some('{') {
                let value = self.take(|c| c != '}');
                self.expect('}')?;
                value
            } else {
                self.take(|c| c != '\n')
            };
            let result = value
                .trim()
                .lines()
                .map(str::trim_start)
                .collect::<Vec<_>>()
                .join("\n");
            return Ok(Some(metadata(&result)));
        }
        self.pos = start;
        Ok(None)
    }

    fn direction(&mut self) -> Option<Direction> {
        let start = self.pos;
        if !self.keyword("direction") {
            return None;
        }
        self.space(true);
        for (word, direction) in [
            ("TB", Direction::TopBottom),
            ("BT", Direction::BottomTop),
            ("LR", Direction::LeftRight),
            ("RL", Direction::RightLeft),
        ] {
            if self.prefix(word) {
                self.take(|c| c != '\n');
                return Some(direction);
            }
        }
        self.pos = start;
        None
    }

    fn entity_statement(&mut self) -> Result<()> {
        let from = self.entity_name(false)?;
        let alias = if self.eat('[') {
            let alias = self.entity_name(false)?;
            self.expect(']')?;
            Some(alias)
        } else {
            None
        };
        let classes = self.style_suffix()?;
        if alias.is_none() {
            if let Some(from_cardinality) = self.cardinality() {
                let identifying = self.relationship_type()?;
                let to_cardinality = self
                    .cardinality()
                    .ok_or_else(|| self.error("expected the right cardinality"))?;
                let to = self.entity_name(false)?;
                let right_classes = self.style_suffix()?;
                self.expect(':')?;
                let label = self.entity_name(true)?;
                self.record_entity(&from, None, Vec::new(), classes);
                self.record_entity(&to, None, Vec::new(), right_classes);
                self.chart.relationships.push(Relationship {
                    from,
                    to,
                    from_cardinality,
                    to_cardinality,
                    identifying,
                    label,
                });
                return Ok(());
            }
        }
        let attributes = if self.eat('{') {
            self.attributes()?
        } else {
            Vec::new()
        };
        self.record_entity(&from, alias, attributes, classes);
        Ok(())
    }

    fn entity_name(&mut self, role: bool) -> Result<String> {
        self.space(false);
        if self.current() == Some('"') {
            let word = self.enclosed('"')?;
            if !role
                && (word.is_empty() || word.contains(['\r', '\n', '\u{b}', '\u{8}', '%', '\\']))
            {
                return Err(self.error("expected a nonempty quoted entity name"));
            }
            return Ok(decode_entity_markers(&word).into_owned());
        }
        let word = self.take(id_char);
        if word.is_empty()
            || word == "1" && self.one_is_cardinality()
            || [
                "ER_DIAGRAM",
                "erDiagram",
                "style",
                "classDef",
                "class",
                "subgraph",
                "end",
                "many",
                "one",
                "to",
            ]
            .iter()
            .any(|reserved| word.eq_ignore_ascii_case(reserved))
            || role && word.as_bytes().first().is_some_and(u8::is_ascii_digit)
        {
            return Err(self.error(if role {
                "expected a relationship label"
            } else {
                "expected an entity name"
            }));
        }
        Ok(decode_entity_markers(&word).into_owned())
    }

    fn enclosed(&mut self, delim: char) -> Result<String> {
        self.pos += 1;
        let word = self.take(|c| c != delim);
        self.expect(delim)?;
        Ok(word)
    }

    fn cardinality(&mut self) -> Option<Cardinality> {
        use Cardinality::*;
        self.space(false);
        for (token, cardinality) in [
            ("||", ExactlyOne),
            ("|o", ZeroOrOne),
            ("o|", ZeroOrOne),
            ("}o", ZeroOrMore),
            ("o{", ZeroOrMore),
            ("}|", OneOrMore),
            ("|{", OneOrMore),
            ("0+", ZeroOrMore),
            ("1+", OneOrMore),
            ("many(0)", ZeroOrMore),
            ("many(1)", OneOrMore),
        ] {
            if self.prefix(token) {
                self.pos += token.len();
                return Some(cardinality);
            }
        }
        for (word, cardinality) in [
            ("one or zero", ZeroOrOne),
            ("zero or one", ZeroOrOne),
            ("one or more", OneOrMore),
            ("one or many", OneOrMore),
            ("zero or more", ZeroOrMore),
            ("zero or many", ZeroOrMore),
            ("only one", ExactlyOne),
            ("many", ZeroOrMore),
            ("one", ExactlyOne),
        ] {
            if self.keyword(word) {
                return Some(cardinality);
            }
        }
        if self.prefix("u") && matches!(self.source.text.get(self.pos + 1), Some('.' | '-' | '|')) {
            self.pos += 1;
            return Some(Parent);
        }
        if self.prefix("1") {
            self.pos += 1;
            if self.one_is_cardinality() {
                return Some(ExactlyOne);
            }
            self.pos -= 1;
        }
        None
    }

    fn one_is_cardinality(&self) -> bool {
        let after = &self.source.text[self.pos..];
        let next = after.first().copied();
        matches!(next, Some('.' | '-')) && matches!(after.get(1), Some('.' | '-'))
            || next.is_some_and(char::is_whitespace)
                && after
                    .iter()
                    .find(|c| !c.is_whitespace())
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '"' | '\''))
    }

    fn relationship_type(&mut self) -> Result<bool> {
        self.space(false);
        for (word, identifying) in [("--", true), ("..", false), (".-", false), ("-.", false)] {
            if self.prefix(word) {
                self.pos += word.len();
                return Ok(identifying);
            }
        }
        if self.keyword("optionally to") {
            Ok(false)
        } else if self.keyword("to") {
            Ok(true)
        } else {
            Err(self.error("expected an identifying or non-identifying relationship"))
        }
    }

    fn attributes(&mut self) -> Result<Vec<Attribute>> {
        let mut rows = Vec::new();
        loop {
            self.space(true);
            if self.eat('}') {
                return Ok(rows);
            }
            let mut data_type = self.attribute_word()?;
            self.space(true);
            if self.eat('?') {
                data_type.push('?');
            }
            let name = self.attribute_word()?;
            self.space(true);
            let mut keys = Vec::new();
            if let Some(key) = self.key() {
                keys.push(key);
                while self.eat(',') {
                    self.space(true);
                    keys.push(
                        self.key().ok_or_else(|| {
                            self.error("expected an attribute key after the comma")
                        })?,
                    );
                }
            }
            self.space(true);
            let comment = if self.current() == Some('"') {
                let value = self.enclosed('"')?;
                Some(decode_entity_markers(&value).into_owned())
            } else {
                None
            };
            rows.push(Attribute {
                data_type,
                name,
                keys,
                comment,
            });
        }
    }

    fn attribute_word(&mut self) -> Result<String> {
        self.space(true);
        if self.current() == Some('`') {
            let word = self.enclosed('`')?;
            if word.is_empty() {
                return Err(self.error("expected a nonempty attribute"));
            }
            return Ok(decode_entity_markers(&word).into_owned());
        }
        let predicate =
            |c: char| c >= '\u{C0}' || c.is_ascii_alphanumeric() || "[]().,_-*".contains(c);
        let start = self.pos;
        let Some(first) = self.current() else {
            return Err(self.error("expected an attribute word or closing brace"));
        };
        if first >= '\u{C0}' || first.is_ascii_alphabetic() || matches!(first, '*' | '_') {
            self.take(predicate);
        }
        if self.current() == Some('~') {
            let line: Vec<_> = self.source.text[self.pos + 1..]
                .iter()
                .take_while(|c| !matches!(c, '\n' | '}'))
                .collect();
            if let Some(last) = line.iter().rposition(|&&c| c == '~') {
                self.pos += last + 2;
                self.take(predicate);
            }
        }
        let word: String = self.source.text[start..self.pos].iter().collect();
        if word.is_empty()
            || ["PK", "FK", "UK"]
                .iter()
                .any(|key| word.eq_ignore_ascii_case(key))
        {
            return Err(self.error("expected an attribute type or name"));
        }
        Ok(decode_entity_markers(&word).into_owned())
    }

    fn key(&mut self) -> Option<String> {
        let start = self.pos;
        for key in ["PK", "FK", "UK"] {
            if self.keyword(key) {
                return Some(self.source.text[start..self.pos].iter().collect());
            }
        }
        None
    }

    fn ids(&mut self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        loop {
            self.space(false);
            let id = self.take(id_char);
            if id.is_empty() {
                return Err(self.error("expected a style or entity identifier"));
            }
            out.push(id);
            if !self.eat(',') {
                return Ok(out);
            }
        }
    }

    fn style_suffix(&mut self) -> Result<Vec<String>> {
        self.space(false);
        if self.prefix(":::") {
            self.pos += 3;
            self.ids()
        } else {
            Ok(Vec::new())
        }
    }

    fn styles(&mut self) -> Result<Vec<String>> {
        let data = self.take(|c| !matches!(c, '\n' | ';'));
        let _ = self.eat(';');
        let values: Vec<_> = data
            .split(',')
            .map(|part| {
                part.chars()
                    .filter(|c| !c.is_whitespace())
                    .collect::<String>()
            })
            .collect();
        if values.iter().any(|v| v.is_empty()) {
            return Err(self.error("expected a style declaration"));
        }
        Ok(values)
    }

    fn set_styles(&mut self, targets: Vec<String>, values: Vec<String>, classes: bool) {
        for id in targets {
            if let Some(&index) = self.entities.get(&id) {
                let e = &mut self.chart.entities[index];
                let list = if classes {
                    &mut e.classes
                } else {
                    &mut e.styles
                };
                list.extend(values.iter().cloned());
            }
            if let Some(&index) = self.groups.get(&id) {
                let g = &mut self.chart.subgraphs[index];
                let list = if classes {
                    &mut g.classes
                } else {
                    &mut g.styles
                };
                list.extend(values.iter().cloned());
            }
        }
    }

    fn record_entity(
        &mut self,
        name: &str,
        alias: Option<String>,
        attributes: Vec<Attribute>,
        classes: Vec<String>,
    ) {
        // Mermaid adds an entity for every name, subgraph names included:
        // those are left out when drawing but take an index.
        let index = *self.entities.entry(name.to_string()).or_insert_with(|| {
            let i = self.chart.entities.len();
            self.chart.entities.push(Entity {
                name: name.to_string(),
                alias: None,
                attributes: Vec::new(),
                classes: vec!["default".into()],
                styles: Vec::new(),
            });
            i
        });
        if let Some(&group) = self.groups.get(name) {
            self.chart.subgraphs[group].classes.extend(classes);
        } else {
            let entity = &mut self.chart.entities[index];
            if entity.alias.is_none() {
                entity.alias = alias;
            }
            entity.attributes.extend(attributes);
            entity.classes.extend(classes);
        }
        if let Some(g) = self.open_groups.last_mut() {
            g.members.push(name.to_owned());
        }
    }

    fn open_group(&mut self) -> Result<()> {
        let id = self.entity_name(false)?.trim().to_owned();
        let title = if self.eat('[') {
            let mut parts = vec![self.entity_name(false)?];
            while !self.eat(']') {
                parts.push(self.entity_name(false)?);
            }
            parts.join(" ")
        } else {
            id.clone()
        };
        self.space(false);
        if !self.at_end() && !self.eat('\n') && !self.eat(';') {
            return Err(self.error("expected a newline after the subgraph header"));
        }
        self.open_groups.push(Subgraph {
            id,
            title: metadata(title.trim()),
            direction: None,
            members: Vec::new(),
            classes: Vec::new(),
            styles: Vec::new(),
        });
        Ok(())
    }

    fn close_group(&mut self) -> Result<()> {
        let Some(mut group) = self.open_groups.pop() else {
            return Err(self.error("unexpected subgraph end"));
        };
        group
            .members
            .retain(|name| self.group_members.insert(name.clone()));
        if let Some(parent) = self.open_groups.last_mut() {
            parent.members.push(group.id.clone());
        }
        self.groups
            .insert(group.id.clone(), self.chart.subgraphs.len());
        self.chart.subgraphs.push(group);
        Ok(())
    }
}

fn id_char(c: char) -> bool {
    !c.is_ascii() || c.is_ascii_alphanumeric() || "_-*.".contains(c)
}

fn metadata(s: &str) -> String {
    decode_entity_markers(&purify::sanitize(s)).into_owned()
}
