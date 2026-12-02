use super::{Region, TextNode, Venn};
use crate::config::DiagramConfig;
use crate::source::{self, Line};
use crate::{Error, ErrorKind, Result};
use std::collections::{BTreeMap, BTreeSet};

/// Parses Mermaid's set, union, text, and style statements.
pub fn parse(src: &str) -> Result<Venn> {
    let source = source::split(src);
    let mut lines = source.lines.iter();
    let header = lines
        .next()
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let mut head = Cursor::new(header.text);
    if !head
        .word()
        .is_some_and(|word| word.eq_ignore_ascii_case("venn-beta"))
    {
        return Err(syntax(header, "expected `venn-beta`"));
    }
    let config =
        DiagramConfig::from_source(source.front_matter.as_deref(), &source.directives, "venn");
    let mut diagram = Venn {
        title: config.title.clone(),
        regions: Vec::new(),
        text_nodes: Vec::new(),
        styles: BTreeMap::new(),
        config,
    };
    let mut known = BTreeSet::new();
    let mut current = None::<Vec<String>>;
    let first = std::iter::once((header, head.rest, false));
    for (line, input, indented) in first.chain(lines.map(|line| (line, line.text, line.offset > 0)))
    {
        let mut cursor = Cursor::new(input);
        while let Some(command) = cursor.word() {
            let command = command.to_ascii_lowercase();
            let error = |message| syntax(line, message);
            match command.as_str() {
                "title" => {
                    diagram.title = Some(cursor.rest.trim_end().to_owned());
                    cursor.rest = "";
                    current = None;
                    break;
                }
                "set" | "union" => {
                    let mut sets = cursor.sets().map_err(error)?;
                    if command == "set" {
                        if sets.len() != 1 {
                            return Err(error("`set` requires one identifier"));
                        }
                        known.insert(sets[0].clone());
                    } else {
                        if sets.len() < 2 {
                            return Err(error("`union` requires at least two identifiers"));
                        }
                        if let Some(unknown) = sets.iter().find(|set| !known.contains(*set)) {
                            return Err(syntax(
                                line,
                                &format!("unknown set identifier `{unknown}`"),
                            ));
                        }
                    }
                    super::render::js_sort(&mut sets);
                    let label = cursor.label().map_err(error)?;
                    let size = if cursor.take(':') {
                        cursor
                            .number()
                            .ok_or_else(|| error("expected a numeric region size"))?
                    } else {
                        10.0 / (sets.len() as f64).powi(2)
                    };
                    diagram.regions.push(Region {
                        sets: sets.clone(),
                        size,
                        label,
                    });
                    current = Some(sets);
                }
                "text" => {
                    let mut sets = if let (true, Some(current)) = (indented, &current) {
                        current.clone()
                    } else {
                        let sets = cursor.sets().map_err(error)?;
                        current = None;
                        sets
                    };
                    super::render::js_sort(&mut sets);
                    let id = cursor
                        .identifier()
                        .map_err(error)?
                        .or_else(|| cursor.number_token().map(str::to_owned))
                        .ok_or_else(|| error("expected a text node label"))?;
                    let label = cursor.label().map_err(error)?;
                    diagram.text_nodes.push(TextNode { sets, id, label });
                }
                "style" => {
                    let mut sets = cursor.sets().map_err(error)?;
                    super::render::js_sort(&mut sets);
                    let styles = diagram.styles.entry(sets).or_default();
                    loop {
                        let key = cursor
                            .word()
                            .ok_or_else(|| error("expected a style name"))?;
                        if !cursor.take(':') {
                            return Err(error("expected `:` in style"));
                        }
                        let value = cursor.style_value().map_err(error)?;
                        styles.insert(key.to_owned(), value);
                        if !cursor.take(',') {
                            break;
                        }
                    }
                    current = None;
                }
                _ => {
                    return Err(error(
                        "expected `set`, `union`, `text`, `style`, or `title`",
                    ))
                }
            }
        }
        if !cursor.rest.is_empty() {
            return Err(syntax(line, "unexpected text in Venn diagram"));
        }
    }
    Ok(diagram)
}

struct Cursor<'a> {
    rest: &'a str,
}

impl<'a> Cursor<'a> {
    fn new(text: &'a str) -> Self {
        let mut quoted = false;
        let mut end = text.len();
        for (index, c) in text.char_indices() {
            if !quoted && text[index..].starts_with("%%") {
                end = index;
                break;
            }
            if c == '"' {
                quoted = !quoted;
            }
        }
        Self {
            rest: text[..end].trim(),
        }
    }

    fn consume(&mut self, bytes: usize) -> &'a str {
        let head = &self.rest[..bytes];
        self.rest = self.rest[bytes..].trim_start();
        head
    }

    fn take(&mut self, expected: char) -> bool {
        if self.rest.starts_with(expected) {
            self.consume(expected.len_utf8());
            return true;
        }
        false
    }

    fn word(&mut self) -> Option<&'a str> {
        let first = *self.rest.as_bytes().first()?;
        if !first.is_ascii_alphabetic() && first != b'_' {
            return None;
        }
        let len = self
            .rest
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(byte))
            .count();
        Some(self.consume(len))
    }

    fn identifier(&mut self) -> std::result::Result<Option<String>, &'static str> {
        if let Some(rest) = self.rest.strip_prefix('"') {
            let len = rest.find('"').ok_or("unclosed quoted text")?;
            let text = self.consume(len + 2);
            Ok(Some(text[1..text.len() - 1].to_owned()))
        } else {
            Ok(self.word().map(str::to_owned))
        }
    }

    fn sets(&mut self) -> std::result::Result<Vec<String>, &'static str> {
        let mut sets = Vec::new();
        loop {
            sets.push(self.identifier()?.ok_or("expected a set identifier")?);
            if !self.take(',') {
                break;
            }
        }
        Ok(sets)
    }

    fn number_token(&mut self) -> Option<&'a str> {
        let len = self
            .rest
            .bytes()
            .take_while(|byte| byte.is_ascii_digit() || b".-+".contains(byte))
            .count();
        self.rest[..len]
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())?;
        Some(self.consume(len))
    }

    fn number(&mut self) -> Option<f64> {
        self.number_token()?.parse().ok()
    }

    fn label(&mut self) -> std::result::Result<Option<String>, &'static str> {
        if !self.take('[') {
            return Ok(None);
        }
        let label = if self.rest.starts_with('"') {
            self.identifier()?.ok_or("expected a quoted label")?
        } else {
            let len = self.rest.find(']').ok_or("unclosed bracket label")?;
            self.consume(len).trim().to_owned()
        };
        if !self.take(']') {
            return Err("unclosed bracket label");
        }
        Ok(Some(label))
    }

    fn style_value(&mut self) -> std::result::Result<String, &'static str> {
        if self.rest.starts_with('"') {
            return self.identifier()?.ok_or("expected a style value");
        }
        let mut parentheses = 0usize;
        let len = self
            .rest
            .char_indices()
            .find_map(|(index, ch)| {
                match ch {
                    ',' if parentheses == 0 => return Some(index),
                    '(' => parentheses += 1,
                    ')' => parentheses = parentheses.saturating_sub(1),
                    _ => {}
                }
                None
            })
            .unwrap_or(self.rest.len());
        if parentheses != 0 || len == 0 {
            return Err("invalid style value");
        }
        Ok(self.consume(len).trim_end().to_owned())
    }
}

fn syntax(line: &Line<'_>, message: &str) -> Error {
    Error::new(ErrorKind::Syntax, line.number, line.offset + 1, message)
}
