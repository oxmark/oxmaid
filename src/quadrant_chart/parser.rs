use super::{Point, PointStyle, Quadrant};
use crate::config::DiagramConfig;
use crate::source::{self, decode_source_entities, source_entity_name};
use crate::{Error, ErrorKind, Result};

/// Parses a Mermaid quadrant chart.
pub fn parse(src: &str) -> Result<Quadrant> {
    let source = source::split(src);
    let mut lines = source.lines.iter();
    let header = lines
        .next()
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let rest = keyword(header.text, "quadrantChart")
        .ok_or_else(|| syntax(header.number, header.offset, "expected `quadrantChart`"))?;
    let config = DiagramConfig::from_source(
        source.front_matter.as_deref(),
        &source.directives,
        "quadrantChart",
    );
    let mut chart = Quadrant {
        title: config.title.clone().unwrap_or_default(),
        config,
        ..Quadrant::default()
    };
    let mut description: Option<(usize, String)> = None;
    let mut description_open = None;
    let first = std::iter::once((header, rest));
    for (line, mut text) in first.chain(lines.map(|line| (line, line.text))) {
        if let Some(opening_line) = description_open.take() {
            text = text.strip_prefix('{').ok_or_else(|| {
                syntax(
                    opening_line,
                    0,
                    "expected `{` after accessibility description",
                )
            })?;
            description = Some((opening_line, String::new()));
        }
        if let Some((_, body)) = description.as_mut() {
            if let Some((end, after)) = text.split_once('}') {
                body.push_str(end);
                chart.acc_description = decode_source_entities(body.trim()).into_owned();
                description = None;
                text = after;
            } else {
                body.push_str(text);
                body.push('\n');
                continue;
            }
        }
        let offset = line.text.len() - text.len();
        let text = before_unquoted(text, "%%");
        let mut rest = text;
        while !rest.trim().is_empty() {
            let start = rest.trim_start();
            let byte = offset + text.len() - start.len();
            let column = line.offset + line.text[..byte].chars().count();
            let error = |message| syntax(line.number, column, message);
            let description_tail = keyword(start, "accDescr");
            if description_tail.is_some_and(str::is_empty) {
                description_open = Some(line.number);
                break;
            }
            if let Some(body) = description_tail.and_then(|tail| tail.strip_prefix('{')) {
                if let Some((desc, after)) = body.split_once('}') {
                    chart.acc_description = decode_source_entities(desc.trim()).into_owned();
                    rest = after;
                    continue;
                }
                description = Some((line.number, format!("{body}\n")));
                break;
            }
            let end = statement_prefix(start);
            let (statement, after) = if ["title", "accTitle", "accDescr"]
                .iter()
                .any(|key| keyword(start, key).is_some())
            {
                (start, "")
            } else {
                (end, start.get(end.len() + 1..).unwrap_or_default())
            };
            rest = after;
            if !statement.trim().is_empty() {
                parse_statement(&mut chart, statement.trim()).map_err(error)?;
            }
        }
    }
    if let Some(line) = description.map(|(line, _)| line).or(description_open) {
        return Err(syntax(line, 0, "unclosed accessibility description"));
    }
    // Mermaid's builder puts later points earlier in the SVG stacking order.
    chart.points.reverse();
    Ok(chart)
}

fn syntax(line: usize, offset: usize, message: &str) -> Error {
    Error::new(ErrorKind::Syntax, line, offset + 1, message)
}

fn keyword<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let rest = text.get(key.len()..)?;
    (text.get(..key.len())?.eq_ignore_ascii_case(key)
        && (rest.is_empty()
            || rest.starts_with(char::is_whitespace)
            || rest.starts_with([':', ';', '{'])
            || rest.starts_with("%%")))
    .then(|| rest.trim_start())
}

fn before_unquoted<'a>(text: &'a str, needle: &str) -> &'a str {
    let mut quoted = false;
    for (index, c) in text.char_indices() {
        if !quoted && text[index..].starts_with(needle) {
            return &text[..index];
        }
        if c == '"' {
            quoted = !quoted;
        }
    }
    text
}

fn statement_prefix(text: &str) -> &str {
    let mut in_label = keyword(text, "classDef").is_none();
    let mut quoted = false;
    let mut entity_end = 0;
    for (index, ch) in text.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        } else if !quoted {
            let tail = &text[index + ch.len_utf8()..];
            match ch {
                '#' if in_label => {
                    if let Some(name) = source_entity_name(tail) {
                        entity_end = index + name.len() + 2;
                    }
                }
                ':' if tail.trim_start().starts_with('[') => in_label = false,
                ';' if index >= entity_end => return &text[..index],
                _ => {}
            }
        }
    }
    text
}

fn parse_statement(chart: &mut Quadrant, statement: &str) -> std::result::Result<(), &'static str> {
    for (key, slot) in [
        ("title", &mut chart.title),
        ("accTitle", &mut chart.acc_title),
        ("accDescr", &mut chart.acc_description),
    ] {
        if let Some(rest) = keyword(statement, key) {
            let body = match key {
                "title" => rest,
                _ => rest
                    .strip_prefix(':')
                    .ok_or("expected `:` after accessibility keyword")?,
            }
            .trim();
            *slot = decode_source_entities(body).into_owned();
            return Ok(());
        }
    }
    for (key, slot) in [("x-axis", &mut chart.x_axis), ("y-axis", &mut chart.y_axis)] {
        if let Some(rest) = keyword(statement, key) {
            let delimiter = before_unquoted(rest, "-->");
            let tail = rest.get(delimiter.len() + 3..);
            let first = if tail.is_some() {
                delimiter.trim_end_matches('-')
            } else {
                delimiter
            };
            slot[0] = label(first)?;
            if let Some(tail) = tail {
                if tail.trim().is_empty() {
                    slot[0].push_str(" ⟶");
                } else {
                    slot[1] = label(tail)?;
                }
            }
            return Ok(());
        }
    }
    for (slot, key) in
        chart
            .quadrants
            .iter_mut()
            .zip(["quadrant-1", "quadrant-2", "quadrant-3", "quadrant-4"])
    {
        if let Some(rest) = keyword(statement, key) {
            *slot = label(rest)?;
            return Ok(());
        }
    }
    if let Some(rest) = keyword(statement, "classDef") {
        let (name, overrides) = rest
            .split_once(char::is_whitespace)
            .ok_or("expected class name and styles")?;
        if name.is_empty() {
            return Err("expected a class name");
        }
        chart.classes.insert(name.to_owned(), styles(overrides)?);
        return Ok(());
    }
    chart.points.push(point(statement)?);
    Ok(())
}

fn label(input: &str) -> std::result::Result<String, &'static str> {
    let raw = input.trim();
    let text = if let Some(quoted) = raw.strip_prefix('"') {
        let body = quoted
            .strip_suffix('"')
            .ok_or("unterminated quoted label")?;
        if body.contains('"') {
            return Err("unexpected quote in label");
        }
        body.strip_prefix('`')
            .and_then(|s| s.strip_suffix('`'))
            .unwrap_or(body)
    } else {
        if raw.contains(['"', ':', '[', ']']) {
            return Err("unquoted punctuation in label");
        }
        raw
    };
    if text.trim().is_empty() {
        return Err("expected a chart label");
    }
    Ok(decode_source_entities(&crate::purify::sanitize(text.trim())).into_owned())
}

fn point(input: &str) -> std::result::Result<Point, &'static str> {
    let mut quoted = false;
    let mut separator = None;
    for (index, c) in input.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if c == ':' && !quoted && input[index + 1..].trim_start().starts_with('[') {
            separator = Some(index);
            break;
        }
    }
    let split = separator.ok_or("expected `label: [x, y]`")?;
    let name = input[..split].trim_end();
    let coords = &input[split + 1..].trim_start()[1..];
    let (coords, overrides) = coords.split_once(']').ok_or("unclosed point coordinates")?;
    let (x, y) = coords
        .split_once(',')
        .ok_or("expected two point coordinates")?;
    let class_start = before_unquoted(name, ":::");
    let class = name
        .get(class_start.len() + 3..)
        .map(|name| name.trim().to_owned());
    if class.as_ref().is_some_and(|name| {
        name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    }) {
        return Err("invalid point class");
    }
    Ok(Point {
        label: label(class_start)?,
        x: coordinate(x)?,
        y: coordinate(y)?,
        class,
        style: styles(overrides)?,
    })
}

fn coordinate(input: &str) -> std::result::Result<f64, &'static str> {
    let input = input.trim();
    let valid = matches!(input, "0" | "1")
        || input
            .strip_prefix("0.")
            .is_some_and(|tail| !tail.is_empty() && tail.bytes().all(|byte| byte.is_ascii_digit()));
    if valid {
        return input.parse().map_err(|_| "invalid point coordinate");
    }
    Err("point coordinates must be between 0 and 1")
}

fn styles(input: &str) -> std::result::Result<PointStyle, &'static str> {
    let mut out = PointStyle::default();
    if input.trim().is_empty() {
        return Ok(out);
    }
    for property in input.split(',') {
        let (key, value) = property
            .split_once(':')
            .ok_or("expected `name: value` in point style")?;
        let value = value.trim();
        match key.trim() {
            "radius" => out.radius = Some(positive_integer(value)?),
            "color" => out.color = Some(color(value)?),
            "stroke-color" => out.stroke_color = Some(color(value)?),
            "stroke-width" => {
                out.stroke_width = Some(positive_integer(
                    value
                        .strip_suffix("px")
                        .ok_or("expected `px` on stroke width")?,
                )?);
            }
            _ => return Err("unsupported point style"),
        }
    }
    Ok(out)
}

fn positive_integer(input: &str) -> std::result::Result<u32, &'static str> {
    if !input.is_empty() && input.bytes().all(|byte| byte.is_ascii_digit()) {
        return input.parse().map_err(|_| "point style value is too large");
    }
    Err("expected a non-negative integer in point style")
}

fn color(input: &str) -> std::result::Result<String, &'static str> {
    let hex = input.strip_prefix('#').unwrap_or(input);
    if matches!(hex.len(), 3 | 6) && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(format!("#{hex}"));
    }
    Err("expected a hexadecimal point color")
}
