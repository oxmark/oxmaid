use super::{Node, TreeView};
use crate::config::DiagramConfig;
use crate::source::{self, Line};
use crate::{Error, ErrorKind, Result};

const BRANCH: [char; 4] = ['├', '└', '┣', '┗'];
const BOX: [char; 8] = ['─', '━', '│', '┃', '├', '└', '┣', '┗'];

/// Parses indented and box-drawing forms of a TreeView.
pub fn parse(src: &str) -> Result<TreeView> {
    let source = source::split(src);
    let mut lines = source.lines.iter().peekable();
    let header = lines
        .next()
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let tail = header
        .text
        .strip_prefix("treeView-beta")
        .ok_or_else(|| syntax(header, "expected `treeView-beta`"))?;
    if !tail.is_empty() && !tail.starts_with(char::is_whitespace) && !tail.starts_with("%%") {
        return Err(syntax(header, "expected `treeView-beta`"));
    }
    let offset = tail.chars().take_while(|ch| ch.is_whitespace()).count();
    let header_body = Line {
        text: tail.trim_start(),
        offset,
        number: header.number,
    };
    let config = DiagramConfig::from_source(
        source.front_matter.as_deref(),
        &source.directives,
        "treeView",
    );
    let mut tree = TreeView {
        nodes: Vec::new(),
        title: config.title.clone(),
        acc_title: None,
        acc_description: None,
        config,
    };
    let raw: Vec<_> = src.lines().collect();
    let normalized = |line: &Line<'_>| {
        let leading: String = raw
            .get(line.number.saturating_sub(1))
            .copied()
            .unwrap_or_default()
            .chars()
            .take_while(|ch| ch.is_whitespace())
            .collect();
        format!(
            "{}{}",
            leading.replace('\t', "    "),
            line.text.replace('\t', "    ")
        )
    };
    let box_mode = tail.trim().is_empty()
        && lines.clone().any(|line| {
            line.text.contains(BOX)
                && !line
                    .text
                    .chars()
                    .all(|c| c.is_whitespace() || matches!(c, '│' | '┃'))
                && !is_metadata(line.text)
        });
    let segment = if box_mode {
        lines
            .clone()
            .filter(|line| !is_metadata(line.text))
            .find_map(|line| {
                let line = normalized(line);
                let byte = line.find(BRANCH)?;
                (byte > 0).then(|| line[..byte].chars().count())
            })
            .unwrap_or(4)
    } else {
        4
    };
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut lines = std::iter::once(&header_body).chain(lines).peekable();
    while let Some(line) = lines.next() {
        let text = line.text.trim_end();
        if text.is_empty() || text.starts_with("%%") {
            continue;
        }
        if tree.nodes.is_empty() {
            if text == "title"
                || text
                    .strip_prefix("title")
                    .is_some_and(|s| s.starts_with(char::is_whitespace))
            {
                tree.title = Some(strip_comment(&text[5..]).trim().to_owned());
                continue;
            }
            if let Some(body) = text
                .strip_prefix("accTitle")
                .and_then(|s| s.trim_start().strip_prefix(':'))
            {
                tree.acc_title = Some(strip_comment(body).trim().to_owned());
                continue;
            }
            if let Some(body) = text.strip_prefix("accDescr").filter(|body| {
                body.trim_start().starts_with([':', '{'])
                    || body.trim().is_empty()
                        && lines.peek().is_some_and(|line| line.text.starts_with('{'))
            }) {
                if let Some(body) = body.trim_start().strip_prefix(':') {
                    tree.acc_description = Some(strip_comment(body).trim().to_owned());
                    continue;
                }
                let mut remaining = body.trim_start();
                if remaining.is_empty() {
                    remaining = lines
                        .next()
                        .ok_or_else(|| syntax(line, "expected accessibility description"))?
                        .text;
                }
                let mut remaining = remaining
                    .strip_prefix('{')
                    .ok_or_else(|| syntax(line, "expected accessibility description block"))?;
                let mut body = String::new();
                loop {
                    if let Some((part, after)) = remaining.split_once('}') {
                        if !strip_comment(after).trim().is_empty() {
                            return Err(syntax(
                                line,
                                "unexpected text after accessibility description",
                            ));
                        }
                        body.push_str(part);
                        break;
                    }
                    body.push_str(remaining);
                    body.push('\n');
                    remaining = lines
                        .next()
                        .ok_or_else(|| syntax(line, "unclosed accessibility description"))?
                        .text;
                }
                tree.acc_description = Some(body.trim().to_owned());
                continue;
            }
        }
        let normalized_line;
        let (level, text) = if box_mode {
            if text
                .chars()
                .all(|ch| ch.is_whitespace() || matches!(ch, '│' | '┃'))
            {
                continue;
            }
            normalized_line = normalized(line);
            if let Some(pos) = normalized_line.find(BRANCH) {
                let depth = (normalized_line[..pos].chars().count() + segment / 2) / segment + 1;
                let node = normalized_line[pos + 3..]
                    .trim_start_matches(['─', '━'])
                    .trim();
                if node.is_empty() {
                    return Err(syntax(line, "expected node after box-drawing prefix"));
                }
                (depth, node)
            } else if text.chars().all(|c| c.is_whitespace() || BOX.contains(&c)) {
                continue;
            } else if line.offset > 0 && !text.contains(BOX) {
                return Err(syntax(
                    line,
                    "expected a box-drawing prefix on the indented node",
                ));
            } else {
                (line.offset, text)
            }
        } else {
            (line.offset, text)
        };
        let mut multiline = String::new();
        let text = if let Some(quote @ ('"' | '\'')) = text.chars().next() {
            if text[quote.len_utf8()..].contains(quote) {
                text
            } else {
                multiline.push_str(text);
                multiline.push_str(&line.text[line.text.trim_end().len()..]);
                for (index, continuation) in raw.iter().enumerate().skip(line.number) {
                    multiline.push('\n');
                    multiline.push_str(continuation);
                    if continuation.contains(quote) {
                        while lines.peek().is_some_and(|next| next.number <= index + 1) {
                            lines.next();
                        }
                        break;
                    }
                }
                &multiline
            }
        } else {
            text
        };
        while stack.last().is_some_and(|entry| entry.0 >= level) {
            stack.pop();
        }
        let parent = stack.last().map(|entry| entry.1);
        let node = parse_node(text, parent).map_err(|message| syntax(line, message))?;
        stack.push((level, tree.nodes.len()));
        tree.nodes.push(node);
    }
    Ok(tree)
}

fn is_metadata(text: &str) -> bool {
    text.starts_with("title ") || text.starts_with("accTitle") || text.starts_with("accDescr")
}

fn parse_node(text: &str, parent: Option<usize>) -> std::result::Result<Node, &'static str> {
    let (name, mut tail) =
        if let Some(quote) = text.chars().next().filter(|ch| matches!(ch, '"' | '\'')) {
            let after = &text[quote.len_utf8()..];
            let (name, tail) = after.split_once(quote).ok_or("unclosed quoted node name")?;
            if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
                return Err("expected space after quoted node name");
            }
            (name, tail.trim_start())
        } else {
            let index = text
                .char_indices()
                .find_map(|(i, ch)| {
                    if !ch.is_whitespace() {
                        return None;
                    }
                    let after = text[i..].trim_start();
                    (after.starts_with(":::")
                        || after.starts_with("icon(")
                        || after.starts_with("##")
                        || after.starts_with("%%"))
                    .then_some(i)
                })
                .unwrap_or(text.len());
            (text[..index].trim_end(), text[index..].trim_start())
        };
    if name.starts_with(":::") || name.starts_with("icon(") || name.starts_with("##") {
        return Err("annotation without a node name");
    }
    let directory = name.ends_with('/');
    let name = name.strip_suffix('/').unwrap_or(name);
    let mut node = Node {
        name: name.into(),
        directory,
        parent,
        description: None,
        class: None,
        icon: None,
    };
    while !tail.is_empty() && !tail.starts_with("%%") {
        if let Some(class) = tail.strip_prefix(":::") {
            let class = class.trim_start();
            let end = class
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                .count();
            if end == 0 || !class.as_bytes()[0].is_ascii_alphabetic() && class.as_bytes()[0] != b'_'
            {
                return Err("invalid node class");
            }
            node.class = Some(class[..end].into());
            tail = class[end..].trim_start();
        } else if let Some(icon) = tail.strip_prefix("icon(") {
            let (name, after) = icon.split_once(')').ok_or("unclosed icon annotation")?;
            if !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b':'))
                || name.matches(':').count() > 1
            {
                return Err("invalid icon reference");
            }
            node.icon = Some(if name.is_empty() { "none" } else { name }.into());
            tail = after.trim_start();
        } else if let Some(desc) = tail.strip_prefix("##") {
            let desc = strip_comment(desc).trim();
            if !desc.is_empty() {
                node.description = Some(crate::purify::sanitize(desc));
            }
            break;
        } else {
            return Err("unexpected annotation after node name");
        }
    }
    Ok(node)
}

fn strip_comment(text: &str) -> &str {
    text.split_once("%%").map_or(text, |(body, _)| body)
}

fn syntax(line: &Line<'_>, message: &str) -> Error {
    Error::new(ErrorKind::Syntax, line.number, line.offset + 1, message)
}
