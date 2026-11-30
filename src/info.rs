//! Mermaid's version display diagram.

use crate::source;
use crate::svg::esc;
use crate::{Error, ErrorKind, RenderOptions, Result};

/// An `info` diagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info;

/// Parses `info`, its optional `showInfo` command, and metadata statements.
pub fn parse(src: &str) -> Result<Info> {
    let source = source::split(src);
    let header = source
        .lines
        .first()
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let Some(rest) = header.text.strip_prefix("info") else {
        return Err(syntax(header, 0));
    };
    if rest.chars().next().is_some_and(|c| !c.is_whitespace()) && !rest.starts_with("%%") {
        return Err(syntax(header, 4));
    }

    let mut allow_command = true;
    let mut description = false;
    let lines = source.lines.iter().skip(1).map(|line| (line, line.text));
    for (line, mut input) in std::iter::once((header, rest)).chain(lines) {
        if description {
            let Some((_, tail)) = input.split_once('}') else {
                continue;
            };
            input = tail;
            description = false;
        }
        let mut statement = input.trim_start();
        if allow_command {
            if let Some(tail) = statement.strip_prefix("showInfo").filter(|tail| {
                tail.is_empty() || tail.starts_with(char::is_whitespace) || tail.starts_with("%%")
            }) {
                statement = tail.trim_start();
                allow_command = false;
            }
        }
        if statement.is_empty() || statement.starts_with("%%") {
            continue;
        }
        allow_command = false;
        if statement == "title"
            || statement
                .strip_prefix("title")
                .is_some_and(|tail| tail.starts_with(char::is_whitespace))
            || statement
                .strip_prefix("accTitle")
                .is_some_and(|tail| tail.trim_start().starts_with(':'))
        {
            continue;
        }
        if let Some(tail) = statement.strip_prefix("accDescr") {
            let tail = tail.trim_start();
            if tail.starts_with(':') {
                continue;
            }
            if let Some(body) = tail.strip_prefix('{') {
                if let Some((_, end)) = body.split_once('}') {
                    let end = end.trim_start();
                    if end.is_empty() || end.starts_with("%%") {
                        continue;
                    }
                    statement = end;
                } else {
                    description = true;
                    continue;
                }
            }
        }
        let offset = line.text.len() - statement.len();
        return Err(syntax(line, line.text[..offset].chars().count()));
    }
    if description {
        return Err(syntax(header, 0));
    }
    Ok(Info)
}

fn syntax(line: &source::Line<'_>, offset: usize) -> Error {
    Error::new(
        ErrorKind::Syntax,
        line.number,
        line.offset + offset + 1,
        "expected `info`, `showInfo`, or diagram metadata",
    )
}

/// Renders the version of Mermaid that Oxmaid targets.
pub fn render(_: &Info, options: &RenderOptions) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" id="{}" width="100%" style="max-width: 400px;" viewBox="0 0 400 100" role="graphics-document document" aria-roledescription="info"><g><text x="100" y="40" class="version" font-size="32" style="text-anchor: middle;">v12.3.0</text></g></svg>"#,
        esc(&options.id_prefix),
    )
}
