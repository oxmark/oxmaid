use super::{Cynefin, Domain, Transition};
use crate::config::DiagramConfig;
use crate::source::{self, Line};
use crate::{Error, ErrorKind, Result};

/// Parses Cynefin domain blocks and transition statements.
pub fn parse(src: &str) -> Result<Cynefin> {
    let source = source::split(src);
    let mut lines = source.lines.iter();
    let header = lines
        .next()
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let tail = header
        .text
        .strip_prefix("cynefin-beta")
        .ok_or_else(|| syntax(header, "expected `cynefin-beta`"))?;
    let tail = tail.strip_prefix(':').unwrap_or(tail).trim_start();
    let config = DiagramConfig::from_source(
        source.front_matter.as_deref(),
        &source.directives,
        "cynefin",
    );
    let mut chart = Cynefin {
        domains: Default::default(),
        transitions: Vec::new(),
        title: config.title.clone(),
        acc_title: None,
        acc_description: None,
        config,
    };
    let mut lines = std::iter::once((header, tail))
        .chain(lines.map(|line| (line, line.text)))
        .peekable();
    let mut domain = None;
    while let Some((line, input)) = lines.next() {
        let error = |message| syntax(line, message);
        let text = input.trim();
        if text.is_empty() || text.starts_with("%%") {
            continue;
        }
        if text == "title"
            || text
                .strip_prefix("title")
                .is_some_and(|rest| rest.starts_with(char::is_whitespace))
        {
            chart.title = Some(strip_comment(&text[5..]).trim().to_owned());
            domain = None;
            continue;
        }
        if let Some(title) = text
            .strip_prefix("accTitle")
            .and_then(|rest| rest.trim_start().strip_prefix(':'))
        {
            chart.acc_title = Some(strip_comment(title).trim().to_owned());
            domain = None;
            continue;
        }
        if let Some(rest) = text.strip_prefix("accDescr") {
            let mut rest = rest.trim_start();
            if let Some(description) = rest.strip_prefix(':') {
                chart.acc_description = Some(strip_comment(description).trim().to_owned());
                domain = None;
                continue;
            }
            if rest.is_empty() && lines.peek().is_some_and(|(_, text)| text.starts_with('{')) {
                rest = lines.next().expect("peeked description").1;
            }
            let mut rest = rest
                .strip_prefix('{')
                .ok_or_else(|| error("expected an accessibility description"))?;
            let mut description = String::new();
            loop {
                if let Some((part, after)) = rest.split_once('}') {
                    if !strip_comment(after).trim().is_empty() {
                        return Err(error("unexpected text after accessibility description"));
                    }
                    description.push_str(part);
                    break;
                }
                description.push_str(rest);
                description.push('\n');
                rest = lines
                    .next()
                    .ok_or_else(|| error("unclosed accessibility description"))?
                    .1;
            }
            chart.acc_description = Some(description.trim().to_owned());
            domain = None;
            continue;
        }
        let mut rest = text;
        while !rest.is_empty() && !rest.starts_with("%%") {
            if rest.starts_with(['\'', '"']) {
                let current = domain.ok_or_else(|| error("item outside a Cynefin domain"))?;
                let (label, tail) = quoted(rest).map_err(error)?;
                chart.domains.entry(current).or_default().push(label);
                rest = tail;
                continue;
            }
            let (name, tail) =
                domain_word(rest).ok_or_else(|| error("expected a Cynefin domain"))?;
            rest = tail;
            if let Some(after) = rest.strip_prefix("-->") {
                let (to, tail) = domain_word(after.trim_start())
                    .ok_or_else(|| error("expected a transition target"))?;
                let (label, tail) = if let Some(label) = tail.strip_prefix(':') {
                    let (label, tail) = quoted(label.trim_start()).map_err(error)?;
                    ((!label.is_empty()).then_some(label), tail)
                } else {
                    (None, tail)
                };
                if !tail.is_empty() && !tail.starts_with("%%") {
                    return Err(error("unexpected text after transition"));
                }
                if name != to {
                    chart.transitions.push(Transition {
                        from: name,
                        to,
                        label,
                    });
                }
                domain = None;
                break;
            }
            domain = Some(name);
            chart.domains.insert(name, Vec::new());
        }
    }
    Ok(chart)
}

fn domain_word(text: &str) -> Option<(Domain, &str)> {
    for (label, domain) in [
        ("complex", Domain::Complex),
        ("complicated", Domain::Complicated),
        ("chaotic", Domain::Chaotic),
        ("clear", Domain::Clear),
        ("confusion", Domain::Confusion),
    ] {
        if let Some(rest) = text.strip_prefix(label).filter(|rest| {
            rest.is_empty()
                || rest.starts_with(char::is_whitespace)
                || rest.starts_with(['\'', '"', ':', '-', '%'])
        }) {
            return Some((domain, rest.trim_start()));
        }
    }
    None
}

fn quoted(text: &str) -> std::result::Result<(String, &str), &'static str> {
    let opener = text
        .chars()
        .next()
        .filter(|ch| matches!(ch, '\'' | '"'))
        .ok_or("expected a quoted label")?;
    let mut escape = false;
    let mut output = String::new();
    for (index, ch) in text.char_indices().skip(1) {
        if escape {
            output.push(match ch {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                _ => ch,
            });
            escape = false;
        } else if ch == '\\' {
            escape = true;
        } else if ch == opener {
            return Ok((output, text[index + opener.len_utf8()..].trim_start()));
        } else {
            output.push(ch);
        }
    }
    Err("unclosed quoted label")
}

fn strip_comment(text: &str) -> &str {
    text.split_once("%%").map_or(text, |(head, _)| head)
}
fn syntax(line: &Line<'_>, message: &str) -> Error {
    Error::new(ErrorKind::Syntax, line.number, line.offset + 1, message)
}
