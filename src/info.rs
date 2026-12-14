//! Mermaid's version display diagram.

use crate::doc;
use crate::dom::Dom;
use crate::source;
use crate::styles::{stylesheet, user_styles, StyleOptions};
use crate::theme::Theme;
use crate::{Error, ErrorKind, RenderOptions, Result};

/// An `info` diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    config: crate::config::DiagramConfig,
}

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
    let config = crate::config::DiagramConfig::from_source(
        source.front_matter.as_deref(),
        &source.directives,
        "info",
    );
    Ok(Info { config })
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
pub fn render(info: &Info, options: &RenderOptions) -> String {
    let config = &info.config;
    let theme = Theme::resolve(config, "info");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style = StyleOptions {
        theme: &theme,
        look: "classic",
        svg_id: &svg_id,
    };
    // Info diagrams register no styles of their own.
    let css = stylesheet(&style, "", &user_styles(config));
    let mut dom = doc::root(id);
    doc::configure_size(&mut dom, "100".into(), "400".into(), true);
    let g = dom.append(Dom::ROOT, "g");
    let text = dom.append(g, "text");
    dom.attr(text, "x", "100")
        .attr(text, "y", "40")
        .attr(text, "class", "version")
        .attr(text, "font-size", "32")
        .style(text, "text-anchor", "middle")
        .text(text, "v12.4.1");
    doc::finish(dom, id, "info", None, None, css)
}
