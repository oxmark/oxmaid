use super::{Node, Treemap};
use crate::config::DiagramConfig;
use crate::source::{self, Line};
use crate::{Error, ErrorKind, Result};

/// Parses quoted section headings and weighted leaves.
pub fn parse(src: &str) -> Result<Treemap> {
    let source = source::split(src);
    let mut lines = source.lines.iter();
    let header = lines
        .next()
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let tail = header
        .text
        .strip_prefix("treemap-beta")
        .or_else(|| header.text.strip_prefix("treemap"))
        .ok_or_else(|| syntax(header, "expected `treemap` or `treemap-beta`"))?;
    if !tail.is_empty()
        && !tail.starts_with(char::is_whitespace)
        && !tail.starts_with("%%")
        && !tail.starts_with(['\'', '"'])
    {
        return Err(syntax(header, "expected `treemap` or `treemap-beta`"));
    }
    let none = tail.trim_start();
    let inline = Line {
        text: none,
        offset: tail.len() - none.len(),
        number: header.number,
    };
    let config = DiagramConfig::from_source(
        source.front_matter.as_deref(),
        &source.directives,
        "treemap",
    );
    let mut tree = Treemap {
        nodes: Vec::new(),
        title: config.title.clone(),
        acc_title: None,
        acc_description: None,
        classes: Default::default(),
        config,
    };
    let mut sections = Vec::new();
    let mut lines = std::iter::once(&inline).chain(lines).peekable();
    while let Some(line) = lines.next() {
        let line_text = line.text.trim_end();
        if line_text.is_empty() || line_text.starts_with("%%") {
            continue;
        }
        if let Some(rest) = keyword(line_text, "title") {
            tree.title = Some(before_comment(rest).trim().to_owned());
            continue;
        }
        if let Some(rest) = line_text
            .strip_prefix("accTitle")
            .and_then(|s| s.trim_start().strip_prefix(':'))
        {
            tree.acc_title = Some(before_comment(rest).trim().to_owned());
            continue;
        }
        if let Some(rest) = line_text.strip_prefix("accDescr") {
            let mut rest = rest.trim_start();
            if let Some(body) = rest.strip_prefix(':') {
                tree.acc_description = Some(before_comment(body).trim().into());
                continue;
            }
            if rest.is_empty() && lines.peek().is_some_and(|line| line.text.starts_with('{')) {
                rest = lines.next().expect("peeked description").text;
            }
            let mut content = rest
                .strip_prefix('{')
                .ok_or_else(|| syntax(line, "expected an accessibility description"))?;
            let mut body = String::new();
            loop {
                if let Some((part, after)) = content.split_once('}') {
                    if !before_comment(after).trim().is_empty() {
                        return Err(syntax(line, "unexpected description suffix"));
                    }
                    body.push_str(part);
                    break;
                }
                body.push_str(content);
                body.push('\n');
                content = lines
                    .next()
                    .ok_or_else(|| syntax(line, "unclosed accessibility description"))?
                    .text;
            }
            tree.acc_description = Some(body.trim().into());
            continue;
        }
        if let Some(rest) = keyword(line_text, "classDef") {
            // Mermaid's `classDef\s+(\w+)(?:\s+([^\n\r;]*))?;?`, then
            // `addClass`: `\,` escapes a comma, `,` and `;` separate styles.
            let (name, values) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let name = name.split(';').next().unwrap_or_default();
            if !identifier(name) || name.len() < 2 {
                return Err(syntax(line, "invalid style class name"));
            }
            let text = values.trim_start();
            let text = text.split(';').next().unwrap_or_default();
            let styles = text
                .replace("\\,", "\u{0}")
                .split([',', ';'])
                .map(|s| s.replace('\u{0}', ","))
                .collect::<Vec<_>>();
            match tree.classes.iter_mut().find(|(n, _)| n == name) {
                Some((_, list)) => list.extend(styles),
                None => tree.classes.push((name.to_owned(), styles)),
            }
            continue;
        }
        let (name, value, class) = node(line_text).map_err(|message| syntax(line, message))?;
        while sections
            .last()
            .is_some_and(|&(indent, _)| indent >= line.offset)
        {
            sections.pop();
        }
        let parent = sections.last().map(|&(_, index)| index);
        if value.is_none() {
            sections.push((line.offset, tree.nodes.len()));
        }
        tree.nodes.push(Node {
            name,
            value,
            parent,
            class,
        });
    }
    Ok(tree)
}

fn node(text: &str) -> std::result::Result<(String, Option<f64>, Option<String>), &'static str> {
    let quote = text
        .chars()
        .next()
        .filter(|ch| matches!(ch, '\'' | '"'))
        .ok_or("expected a quoted section or leaf name")?;
    let (name, tail) = text[quote.len_utf8()..]
        .split_once(quote)
        .ok_or("unclosed quoted node name")?;
    let tail = before_comment(tail).trim();
    let (tail, class) = if let Some((tail, class)) = tail.split_once(":::") {
        let class = class.trim();
        // The blank before `:::` lexes as an indentation token, which
        // Mermaid's grammar rejects there.
        if tail.ends_with(char::is_whitespace) {
            return Err("unexpected blank before `:::`");
        }
        if !identifier(class) {
            return Err("invalid node class");
        }
        (tail.trim_end(), Some(class.to_owned()))
    } else {
        (tail, None)
    };
    let value = if tail.is_empty() {
        None
    } else {
        let input = tail
            .strip_prefix([':', ','])
            .ok_or("expected `:` or `,` before leaf value")?
            .trim();
        if !input
            .bytes()
            .all(|c| c.is_ascii_digit() || b".,_".contains(&c))
        {
            return Err("invalid treemap weight");
        }
        let input = input.replace(',', "");
        // parseFloat ignores the remainder after a second decimal point or an underscore.
        let end = input.split_once('_').map_or(input.as_str(), |(a, _)| a);
        let end = end
            .find('.')
            .and_then(|dot| end[dot + 1..].find('.').map(|next| dot + 1 + next))
            .map_or(end, |index| &end[..index]);
        Some(
            end.parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or("expected a finite leaf value")?,
        )
    };
    Ok((name.into(), value, class))
}

fn identifier(word: &str) -> bool {
    word.as_bytes()
        .first()
        .is_some_and(|&c| c.is_ascii_alphabetic() || c == b'_')
        && word.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn keyword<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.strip_prefix(key)
        .filter(|s| s.is_empty() || s.starts_with(char::is_whitespace))
        .map(str::trim_start)
}

fn before_comment(text: &str) -> &str {
    text.split_once("%%").map_or(text, |(head, _)| head)
}
fn syntax(line: &Line<'_>, message: &str) -> Error {
    Error::new(ErrorKind::Syntax, line.number, line.offset + 1, message)
}
