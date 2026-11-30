use std::collections::BTreeMap;

use crate::source::decode_entity_markers;
use crate::Result;

use super::{parser::Parser, JsonRow};

enum Json {
    Object(Vec<(String, Json)>),
    Array(Vec<Json>),
    Scalar(String),
}

pub(super) fn parse_rows(parser: &mut Parser) -> Result<Vec<JsonRow>> {
    parser.space();
    if !parser.at("{") {
        return Err(parser.error("expected a JSON object"));
    }
    let value = value(parser, 0)?;
    let mut rows = Vec::new();
    flatten(value, "", &mut rows);
    Ok(rows)
}

fn value(parser: &mut Parser, depth: usize) -> Result<Json> {
    if depth > 128 {
        return Err(parser.error("JSON nesting exceeds 128 levels"));
    }
    parser.whitespace();
    if parser.take("{") {
        let mut entries: Vec<(String, Json)> = Vec::new();
        let mut seen = BTreeMap::<String, usize>::new();
        parser.whitespace();
        if parser.take("}") {
            return Ok(Json::Object(entries));
        }
        loop {
            let key = string(parser)?;
            parser.whitespace();
            if !parser.take(":") {
                return Err(parser.error("expected ':' after a JSON key"));
            }
            let val = value(parser, depth + 1)?;
            if let Some(&i) = seen.get(&key) {
                entries[i].1 = val;
            } else {
                seen.insert(key.clone(), entries.len());
                entries.push((key, val));
            }
            parser.whitespace();
            if parser.take("}") {
                break;
            }
            if !parser.take(",") {
                return Err(parser.error("expected ',' or '}' in JSON object"));
            }
            parser.whitespace();
        }
        Ok(Json::Object(entries))
    } else if parser.take("[") {
        let mut entries = Vec::new();
        parser.whitespace();
        if parser.take("]") {
            return Ok(Json::Array(entries));
        }
        loop {
            entries.push(value(parser, depth + 1)?);
            parser.whitespace();
            if parser.take("]") {
                break;
            }
            if !parser.take(",") {
                return Err(parser.error("expected ',' or ']' in JSON array"));
            }
        }
        Ok(Json::Array(entries))
    } else if parser.at("\"") {
        string(parser).map(Json::Scalar)
    } else if let Some(literal) = ["true", "false", "null"]
        .into_iter()
        .find(|s| parser.take(s))
    {
        Ok(Json::Scalar(literal.into()))
    } else {
        let start = parser.pos;
        parser.take("-");
        if !parser.take("0") {
            digits(parser)?;
        }
        if parser.take(".") {
            digits(parser)?;
        }
        if parser.take("e") || parser.take("E") {
            if !parser.take("+") {
                parser.take("-");
            }
            digits(parser)?;
        }
        let value: f64 = parser
            .slice(start)
            .parse()
            .map_err(|_| parser.error("invalid JSON number"))?;
        let formatted = if value.is_infinite() {
            if value.is_sign_negative() {
                "-Infinity".into()
            } else {
                "Infinity".into()
            }
        } else if value == 0.0 {
            "0".into()
        } else {
            value.to_string()
        };
        Ok(Json::Scalar(formatted))
    }
}

fn digits(parser: &mut Parser) -> Result<()> {
    let from = parser.pos;
    parser.skip_until(|c| !c.is_ascii_digit());
    if parser.pos > from {
        Ok(())
    } else {
        Err(parser.error("expected JSON digits"))
    }
}

fn string(parser: &mut Parser) -> Result<String> {
    if !parser.take("\"") {
        return Err(parser.error("expected a double-quoted JSON string"));
    }
    let mut text = String::new();
    while let Some(c) = parser.current() {
        parser.pos += 1;
        match c {
            '"' => return Ok(decode_entity_markers(&text).into_owned()),
            '\\' => {
                let escape = parser
                    .current()
                    .ok_or_else(|| parser.error("unclosed JSON string"))?;
                parser.pos += 1;
                let c = match escape {
                    '"' | '\\' | '/' => escape,
                    'b' => '\u{08}',
                    'f' => '\u{0c}',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'u' => {
                        let high = hex(parser)?;
                        if (0xd800..=0xdbff).contains(&high) && parser.take("\\u") {
                            let low = hex(parser)?;
                            if (0xdc00..=0xdfff).contains(&low) {
                                char::from_u32(0x10000 + ((high - 0xd800) << 10) + low - 0xdc00)
                                    .unwrap_or(char::REPLACEMENT_CHARACTER)
                            } else {
                                return Err(parser.error("invalid JSON surrogate pair"));
                            }
                        } else {
                            char::from_u32(high).unwrap_or(char::REPLACEMENT_CHARACTER)
                        }
                    }
                    _ => return Err(parser.error("unknown JSON string escape")),
                };
                text.push(c);
            }
            c if c <= '\u{1f}' => {
                return Err(parser.error("unescaped control character in JSON string"))
            }
            c => text.push(c),
        }
    }
    Err(parser.error("unclosed JSON string"))
}

fn hex(parser: &mut Parser) -> Result<u32> {
    let mut value = 0;
    for _ in 0..4 {
        let c = parser
            .current()
            .and_then(|ch| ch.to_digit(16))
            .ok_or_else(|| parser.error("expected a four-digit JSON Unicode escape"))?;
        parser.pos += 1;
        value = value * 16 + c;
    }
    Ok(value)
}

fn flatten(value: Json, path: &str, rows: &mut Vec<JsonRow>) {
    match value {
        Json::Object(entries) if !entries.is_empty() => {
            for (key, value) in entries {
                let key = if path.is_empty() {
                    key
                } else {
                    format!("{path}.{key}")
                };
                flatten(value, &key, rows);
            }
        }
        Json::Array(values) if !values.is_empty() => {
            if values.iter().all(|value| matches!(value, Json::Scalar(_))) {
                for (i, value) in values.into_iter().enumerate() {
                    let Json::Scalar(value) = value else {
                        unreachable!("checked scalar array")
                    };
                    row(if i == 0 { path } else { "" }, path, value, rows);
                }
            } else {
                for (i, value) in values.into_iter().enumerate() {
                    flatten(value, &format!("{path}[{i}]"), rows);
                }
            }
        }
        Json::Object(_) => row(path, path, "{}".into(), rows),
        Json::Array(_) => row(path, path, "[]".into(), rows),
        Json::Scalar(value) => row(path, path, value, rows),
    }
}

fn row(key: &str, accessible_key: &str, value: String, rows: &mut Vec<JsonRow>) {
    rows.push(JsonRow {
        key: key.into(),
        accessible_key: accessible_key.into(),
        value,
    });
}
