use super::{Column, Item, Kanban};
use crate::config::{parse_shape_data, DiagramConfig, Value};
use crate::source::{self, Line};
use crate::{Error, ErrorKind, Result};

/// Parses headings, indented cards, and optional task metadata.
pub fn parse(src: &str) -> Result<Kanban> {
    let source = source::split(src);
    let mut lines = source.lines.iter();
    let first = lines
        .next()
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let rest = first.text.get(6..).unwrap_or_default();
    if !first
        .text
        .get(..6)
        .is_some_and(|head| head.eq_ignore_ascii_case("kanban"))
        || !(rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with("%%"))
    {
        return Err(syntax(first, "expected `kanban`"));
    }
    let mut board = Kanban {
        columns: Vec::new(),
        config: DiagramConfig::from_source(
            source.front_matter.as_deref(),
            &source.directives,
            "kanban",
        ),
    };
    let header_tail = rest.trim_start();
    let first_node = Line {
        number: first.number,
        text: header_tail,
        offset: rest.len() - header_tail.len(),
    };
    let mut lines = std::iter::once(&first_node).chain(lines);
    let mut section_offset = None;
    let mut last_is_card = false;
    while let Some(line) = lines.next() {
        let text = unquoted_comment(line.text).trim();
        if text.is_empty() {
            continue;
        }
        if let Some(class) = text.strip_prefix(":::") {
            let item = last_item(&mut board, last_is_card)
                .ok_or_else(|| syntax(line, "class without a node"))?;
            item.class = Some(crate::purify::sanitize(class.trim()));
            continue;
        }
        if let Some(icon) = text.strip_prefix("::icon(") {
            let icon = icon
                .strip_suffix(')')
                .ok_or_else(|| syntax(line, "unclosed icon"))?;
            let item = last_item(&mut board, last_is_card)
                .ok_or_else(|| syntax(line, "icon without a node"))?;
            item.icon = Some(crate::purify::sanitize(icon.trim()));
            continue;
        }
        let mut statement = text.to_owned();
        let mut metadata = false;
        loop {
            let complete = match outside(&statement, "@{") {
                Some(index) => {
                    metadata = true;
                    metadata_end(&statement[index + 2..]).is_some()
                }
                None => shape(&statement).map_or(true, |(_, label)| label_end(label).is_some()),
            };
            if complete {
                break;
            }
            let next = lines.next().ok_or_else(|| {
                syntax(
                    line,
                    if metadata {
                        "unclosed card metadata"
                    } else {
                        "unclosed card label"
                    },
                )
            })?;
            statement.push('\n');
            if metadata {
                statement.extend(std::iter::repeat(' ').take(next.offset));
            }
            statement.push_str(next.text);
        }
        let item = parse_item(&statement, line)?;
        let level = *section_offset.get_or_insert(line.offset);
        if line.offset < level {
            return Err(syntax(
                line,
                "section is less indented than the first section",
            ));
        }
        last_is_card = line.offset > level;
        if last_is_card {
            board
                .columns
                .last_mut()
                .expect("first node is a section")
                .cards
                .push(item);
        } else {
            board.columns.push(Column {
                heading: item,
                cards: Vec::new(),
            });
        }
    }
    if board.columns.is_empty() {
        return Err(syntax(first, "expected at least one Kanban section"));
    }
    Ok(board)
}

fn last_item(board: &mut Kanban, is_card: bool) -> Option<&mut Item> {
    let column = board.columns.last_mut()?;
    if is_card {
        column.cards.last_mut()
    } else {
        Some(&mut column.heading)
    }
}

fn syntax(line: &Line<'_>, message: &str) -> Error {
    Error::new(ErrorKind::Syntax, line.number, line.offset + 1, message)
}

fn unquoted_comment(text: &str) -> &str {
    outside(text, "%%").map_or(text, |start| &text[..start])
}

fn outside(text: &str, delimiter: &str) -> Option<usize> {
    let mut quoted = false;
    for (index, c) in text.char_indices() {
        if !quoted && text[index..].starts_with(delimiter) {
            return Some(index);
        }
        if c == '"' {
            quoted = !quoted;
        }
    }
    None
}

fn shape(statement: &str) -> Option<(&str, &str)> {
    let start = statement.find(['[', '(', ')', '{'])?;
    let delimiter = ["((", "))", "{{", "(-", "[", "(", ")"]
        .into_iter()
        .find(|delimiter| statement[start..].starts_with(delimiter))?;
    let start = if delimiter == ")" && statement[..start].ends_with('-') {
        start - 1
    } else {
        start
    };
    let closer = delimiter.len() + usize::from(statement[start..].starts_with("-)"));
    Some((&statement[..start], &statement[start + closer..]))
}

fn label_end(label: &str) -> Option<usize> {
    let slice = label.trim_start();
    let offset = label.len() - slice.len();
    if let Some(body) = slice.strip_prefix('"') {
        let end = if let Some(md) = body.strip_prefix('`') {
            md.find("`\"").map(|end| end + 3)?
        } else {
            body.find('"').map(|end| end + 2)?
        };
        let remainder = slice[end..].trim_start();
        return remainder
            .starts_with([')', ']', '}', '('])
            .then_some(label.len() - remainder.len());
    }
    let end = slice.find([')', ']', '}', '('])?;
    let trailing_dash = slice[end..].starts_with(')') && slice[..end].ends_with('-');
    Some(offset + end - usize::from(trailing_dash))
}

fn metadata_end(input: &str) -> Option<usize> {
    let mut quoted = None;
    let mut depth = 0usize;
    let mut escaped = false;
    for (index, c) in input.char_indices() {
        if let Some(quote) = quoted {
            if !escaped && c == quote {
                quoted = None;
            }
            escaped = !escaped && quote == '"' && c == '\\';
        } else {
            match c {
                '\'' | '"' => quoted = Some(c),
                '{' => depth += 1,
                '}' if depth == 0 => return Some(index),
                '}' => depth -= 1,
                _ => {}
            }
        }
    }
    None
}

fn parse_item(text: &str, line: &Line<'_>) -> Result<Item> {
    let mut data = Value::Null;
    let name = if let Some(index) = outside(text, "@{") {
        let body = &text[index + 2..];
        let end = metadata_end(body).ok_or_else(|| syntax(line, "unclosed card metadata"))?;
        if !body[end + 1..].trim().is_empty() {
            return Err(syntax(line, "unexpected text after card metadata"));
        }
        data = parse_shape_data(&body[..end]);
        text[..index].trim_end()
    } else {
        text
    };
    let (id, label) = if let Some((id, label)) = shape(name) {
        let end = label_end(label).ok_or_else(|| syntax(line, "unclosed card label"))?;
        let tail = &label[end..];
        let closing = ["))", "}}", "((", "(-", "-)", ")", "]", "("]
            .into_iter()
            .find(|closing| tail.starts_with(closing))
            .ok_or_else(|| syntax(line, "invalid card closing delimiter"))?;
        if !tail[closing.len()..].trim().is_empty() {
            return Err(syntax(line, "unexpected text after card label"));
        }
        let label = label[..end].trim();
        let label = label
            .strip_prefix('"')
            .and_then(|inner| inner.strip_suffix('"'))
            .unwrap_or(label);
        let label = label
            .strip_prefix('`')
            .and_then(|inner| inner.strip_suffix('`'))
            .unwrap_or(label);
        let id = if id.trim().is_empty() {
            label
        } else {
            id.trim()
        };
        (id, label)
    } else {
        (name, name)
    };
    if id.is_empty() || label.is_empty() || id.contains(['{', '}', '@']) {
        return Err(syntax(line, "expected card id and label"));
    }
    let field = |key: &str| match data.get(key) {
        Some(Value::Str(value)) if !value.is_empty() => Some(value.clone()),
        Some(Value::Num(value)) if *value != 0.0 => Some(value.to_string()),
        Some(Value::Bool(true)) => Some("true".into()),
        _ => None,
    };
    if let Some(shape) =
        field("shape").filter(|shape| shape.bytes().any(|c| c.is_ascii_uppercase() || c == b'_'))
    {
        return Err(Error::new(
            ErrorKind::Syntax,
            line.number,
            line.offset + 1,
            format!("invalid card shape `{shape}`"),
        ));
    }
    Ok(Item {
        id: crate::purify::sanitize(id),
        label: crate::purify::sanitize(&field("label").unwrap_or_else(|| label.into())),
        assigned: field("assigned"),
        ticket: field("ticket"),
        priority: field("priority"),
        icon: field("icon"),
        class: None,
    })
}
