use std::collections::HashSet;

use crate::config::DiagramConfig;
use crate::{source, Error, ErrorKind, Result};

use super::{
    Data, DataBlock, DataFormat, EntityType, EventModeling, Frame, FrameKind, Note, Scenario, Step,
};

/// Parses a Mermaid Event Modeling diagram.
pub fn parse(src: &str) -> Result<EventModeling> {
    parse_with_keywords(src).map(|(diagram, _)| diagram)
}

/// [`parse`], with the entity type keyword each frame is written with.
pub(crate) fn parse_with_keywords(src: &str) -> Result<(EventModeling, Vec<String>)> {
    let src = src.replace("\r\n", "\n").replace('\r', "\n");
    let parts = source::split(&src);
    let config = DiagramConfig::from_source(
        parts.front_matter.as_deref(),
        &parts.directives,
        "eventmodeling",
    );
    let mut diagram = EventModeling {
        frames: Vec::new(),
        entities: Vec::new(),
        data: Vec::new(),
        notes: Vec::new(),
        scenarios: Vec::new(),
        title: config.title.clone(),
        config,
    };
    let mut parser = Parser {
        src: &src,
        pos: 0,
        keywords: Vec::new(),
    };
    let Some(header) = parts.lines.first() else {
        return Err(parser.error("expected an eventmodeling diagram header"));
    };
    let byte = raw_offset(&src, header.number, header.offset);
    parser.pos = byte;
    if parser.word() != Some("eventmodeling")
        || !parser.rest().chars().next().is_none_or(char::is_whitespace)
            && !parser.rest().starts_with("%%")
    {
        return Err(parser.error_at(byte, "expected an eventmodeling diagram header"));
    }

    let mut frame_ids = HashSet::new();
    while parser.skip()? {
        let start = parser.pos;
        match parser.word() {
            Some(kind @ ("tf" | "timeframe" | "rf" | "resetframe")) => {
                let kind = match kind {
                    "tf" | "timeframe" => FrameKind::Time,
                    _ => FrameKind::Reset,
                };
                let frame = parser.frame(kind)?;
                if !frame_ids.insert(frame.id.clone()) {
                    return Err(
                        parser.error_at(start, format!("duplicate frame ID {:?}", frame.id))
                    );
                }
                diagram.frames.push(frame);
            }
            Some("entity") => diagram.entities.push(parser.qualified_name()?),
            Some("data") => diagram.data.push(DataBlock {
                id: parser.identifier()?.to_owned(),
                data: parser.data_block()?,
            }),
            Some("note") => diagram.notes.push(Note {
                frame: parser.frame_id()?.to_owned(),
                data: parser.data_block()?,
            }),
            Some("gwt") => diagram.scenarios.push(parser.scenario()?),
            _ => {
                return Err(
                    parser.error_at(start, "expected a frame, entity, data, note or scenario")
                )
            }
        }
    }
    Ok((
        diagram,
        parser.keywords.into_iter().map(str::to_owned).collect(),
    ))
}

fn raw_offset(src: &str, line: usize, column: usize) -> usize {
    let line_start = src
        .match_indices('\n')
        .take(line - 1)
        .last()
        .map_or(0, |(i, _)| i + 1);
    line_start
        + src[line_start..]
            .char_indices()
            .nth(column)
            .map_or(0, |(i, _)| i)
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    /// Each frame's entity type, as written.
    keywords: Vec<&'a str>,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn error(&self, message: impl Into<String>) -> Error {
        self.error_at(self.pos, message)
    }

    fn error_at(&self, at: usize, message: impl Into<String>) -> Error {
        let before = &self.src[..at];
        let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
        let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn take(&mut self, token: &str) -> bool {
        if self.rest().starts_with(token) {
            self.pos += token.len();
            true
        } else {
            false
        }
    }

    fn skip(&mut self) -> Result<bool> {
        loop {
            self.pos = self.src.len() - self.rest().trim_start().len();
            if self.take("/*") {
                let Some(i) = self.rest().find("*/") else {
                    return Err(self.error_at(self.pos - 2, "unterminated comment"));
                };
                self.pos += i + 2;
            } else if let Some(i) = self.rest().strip_prefix("%%{").and_then(|s| s.find("}%%")) {
                self.pos += i + 6;
            } else if self.rest().starts_with("%%") || self.rest().starts_with("//") {
                self.pos += self.rest().find('\n').unwrap_or(self.rest().len());
            } else {
                return Ok(!self.rest().is_empty());
            }
        }
    }

    fn word(&mut self) -> Option<&'a str> {
        let bytes = self.rest().as_bytes();
        if !bytes
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        {
            return None;
        }
        let n = bytes
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count();
        let word = &self.rest()[..n];
        self.pos += n;
        Some(word)
    }

    fn keyword(&mut self, word: &str) -> Result<bool> {
        self.skip()?;
        let at = self.pos;
        if self.word() == Some(word) {
            return Ok(true);
        }
        self.pos = at;
        Ok(false)
    }

    fn symbol(&mut self, token: &str) -> Result<bool> {
        self.skip()?;
        Ok(self.take(token))
    }

    fn frame_id(&mut self) -> Result<&'a str> {
        self.skip()?;
        let n = self
            .rest()
            .bytes()
            .take_while(u8::is_ascii_digit)
            .take(3)
            .count();
        if n == 0 {
            return Err(self.error("expected a one to three digit frame ID"));
        }
        let id = &self.rest()[..n];
        self.pos += n;
        Ok(id)
    }

    fn identifier(&mut self) -> Result<&'a str> {
        self.skip()?;
        let start = self.pos;
        if let Some(word) = self.word() {
            if !matches!(
                word,
                "eventmodeling"
                    | "tf"
                    | "timeframe"
                    | "rf"
                    | "resetframe"
                    | "entity"
                    | "data"
                    | "note"
                    | "gwt"
                    | "given"
                    | "when"
                    | "then"
            ) && entity_type(word).is_none()
                && data_format(word).is_none()
            {
                return Ok(word);
            }
        }
        Err(self.error_at(start, "expected an identifier"))
    }

    fn qualified_name(&mut self) -> Result<String> {
        let mut name = self.identifier()?.to_owned();
        while self.symbol(".")? {
            name.push('.');
            name.push_str(self.identifier()?);
        }
        Ok(name)
    }

    fn entity_type(&mut self) -> Result<EntityType> {
        self.skip()?;
        let start = self.pos;
        let word = self.word();
        let kind = word
            .and_then(entity_type)
            .ok_or_else(|| self.error_at(start, "expected an entity type"))?;
        self.keywords.extend(word);
        Ok(kind)
    }

    fn data_format(&mut self) -> Result<Option<DataFormat>> {
        if !self.symbol("`")? {
            return Ok(None);
        }
        self.skip()?;
        let start = self.pos;
        let format = self
            .word()
            .and_then(data_format)
            .ok_or_else(|| self.error_at(start, "expected a data format"))?;
        if !self.symbol("`")? {
            return Err(self.error("expected a closing backtick after the data format"));
        }
        Ok(Some(format))
    }

    fn inline_data(&mut self) -> Result<Option<Data>> {
        let format = self.data_format()?;
        self.skip()?;
        let line = self.rest().split('\n').next().unwrap_or("");
        let close = match line.as_bytes().first() {
            Some(b'{') => '}',
            Some(b'"') => '"',
            Some(b'\'') => '\'',
            _ if format.is_some() => return Err(self.error("expected inline data")),
            _ => return Ok(None),
        };
        let Some(end) = line[1..].rfind(close) else {
            return Err(self.error("unterminated inline data"));
        };
        let n = end + 2;
        self.pos += n;
        Ok(Some(Data {
            format,
            value: line[..n].to_owned(),
        }))
    }

    fn data_block(&mut self) -> Result<Data> {
        let format = self.data_format()?;
        self.skip()?;
        let at = self.pos;
        let body = self.rest();
        let opening = body
            .strip_prefix('{')
            .and_then(|s| s.trim_start_matches([' ', '\t']).strip_prefix('\n'));
        let Some(opening) = opening else {
            return Err(self.error("expected a data block starting with a brace and a newline"));
        };
        let mut n = body.len() - opening.len();
        for line in opening.split_inclusive('\n') {
            if let Some(suffix) = line.strip_prefix('}') {
                if suffix.chars().next().is_none_or(char::is_whitespace) {
                    self.pos += n + 1;
                    return Ok(Data {
                        format,
                        value: body[..n + 1].to_owned(),
                    });
                }
            }
            n += line.len();
        }
        Err(self.error_at(at, "unterminated data block"))
    }

    fn frame(&mut self, kind: FrameKind) -> Result<Frame> {
        let id = self.frame_id()?.to_owned();
        let entity_type = self.entity_type()?;
        let entity = self.qualified_name()?;
        let mut sources = Vec::new();
        while self.symbol("->>")? {
            sources.push(self.frame_id()?.to_owned());
        }
        let data_reference = if self.symbol("[[")? {
            let id = self.identifier()?.to_owned();
            if !self.symbol("]]")? {
                return Err(self.error("expected closing brackets after the data reference"));
            }
            Some(id)
        } else {
            None
        };
        let inline_data = self.inline_data()?;
        Ok(Frame {
            id,
            kind,
            entity_type,
            entity,
            sources,
            data_reference,
            inline_data,
        })
    }

    fn scenario(&mut self) -> Result<Scenario> {
        let frame = self.frame_id()?.to_owned();
        if !self.keyword("given")? {
            return Err(self.error("expected 'given' after the scenario's frame ID"));
        }
        let given = self.steps()?;
        let when = if self.keyword("when")? {
            self.steps()?
        } else {
            Vec::new()
        };
        if !self.keyword("then")? {
            return Err(self.error("expected 'then' in the scenario"));
        }
        let then = self.steps()?;
        Ok(Scenario {
            frame,
            given,
            when,
            then,
        })
    }

    fn steps(&mut self) -> Result<Vec<Step>> {
        let mut steps = Vec::new();
        loop {
            self.skip()?;
            let start = self.pos;
            let Some(entity_type) = self.word().and_then(entity_type) else {
                self.pos = start;
                if steps.is_empty() {
                    return Err(self.error("expected a typed scenario step"));
                }
                return Ok(steps);
            };
            steps.push(Step {
                entity_type,
                entity: self.identifier()?.to_owned(),
            });
        }
    }
}

fn entity_type(word: &str) -> Option<EntityType> {
    Some(match word {
        "ui" => EntityType::Ui,
        "pcr" | "processor" => EntityType::Processor,
        "cmd" | "command" => EntityType::Command,
        "rmo" | "readmodel" => EntityType::ReadModel,
        "evt" | "event" => EntityType::Event,
        _ => return None,
    })
}

fn data_format(word: &str) -> Option<DataFormat> {
    Some(match word {
        "json" => DataFormat::Json,
        "jsobj" => DataFormat::JsObject,
        "figma" => DataFormat::Figma,
        "salt" => DataFormat::Salt,
        "uri" => DataFormat::Uri,
        "md" => DataFormat::Markdown,
        "html" => DataFormat::Html,
        "text" => DataFormat::Text,
        _ => return None,
    })
}
