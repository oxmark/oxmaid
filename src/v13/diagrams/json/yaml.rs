//! The YAML diagram's parser: `packages/diagram-json/src/parser/yaml.ts` and `yaml-build.ts`.
//! A header, statements as in a JSON diagram, then one YAML document to the end of the text,
//! made into the JSON diagram's model. The first error rejects the source; the tokens the
//! TypeScript lexes the body into only colour an editor's text.

use std::collections::HashMap;
use std::ops::Range;

use super::lexer::{lex_yaml, yaml_header_end};
use super::model::{AliasTarget, JsonModel, Node, Val};
use super::parser::{index_path, key_path, Parser, MAX_JSON_DEPTH, ROOT_PATH};
use crate::v13::core::config::value::Value;
use crate::v13::core::preprocess::yaml::{parse_yaml_tree, NodeKind, Style, Tree};
use crate::v13::core::preprocess::{diagram_start, is_space, Preprocessed};
use crate::v13::core::svg::style::js_trim;
use crate::{Error, Result};

/// The most text the scalar aliases of one document may repeat.
const MAX_ALIAS_TEXT: usize = 2_000_000;

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// The end of the line of `at`, and where the next one starts.
fn line_at(src: &str, at: usize) -> (usize, usize) {
    let b = src.as_bytes();
    let end = b[at..]
        .iter()
        .position(|&c| c == b'\n' || c == b'\r')
        .map_or(b.len(), |p| at + p);
    let next = match &b[end..] {
        [] => end,
        [b'\r', b'\n', ..] => end + 2,
        _ => end + 1,
    };
    (end, next)
}

/// `scanHeader`: where the header is, or `None` when it is not `yaml` or `yaml-beta` alone on
/// its line. Directives may stand in and after it.
fn scan_header(src: &str, pre: &Preprocessed) -> Option<Range<usize>> {
    let b = src.as_bytes();
    let directives: HashMap<usize, usize> = pre
        .directives
        .iter()
        .filter(|d| !d.range.is_empty())
        .map(|d| (d.range.start, d.range.end))
        .collect();
    let start = diagram_start(src, pre);
    let mut pos = start;
    let mut end = start;
    let mut word = Vec::new();
    while pos < b.len() {
        if let Some(&after) = directives.get(&pos) {
            pos = after;
            continue;
        }
        if is_blank(b[pos]) || b[pos] == b'\n' || b[pos] == b'\r' || b[pos..].starts_with(b"%%") {
            break;
        }
        word.push(b[pos]);
        pos += 1;
        end = pos;
    }
    loop {
        if let Some(&after) = directives.get(&pos) {
            pos = after;
        } else if pos < b.len() && is_blank(b[pos]) {
            pos += 1;
        } else {
            break;
        }
    }
    let alone = pos >= b.len() || matches!(b[pos], b'\n' | b'\r') || b[pos..].starts_with(b"%%");
    (alone && matches!(word.as_slice(), b"yaml" | b"yaml-beta")).then_some(start..end)
}

/// `detectYaml`: `/^\s*yaml(?:-beta)?(?![\w-])/` where the diagram starts.
pub(super) fn is_yaml_header(src: &str, pre: &Preprocessed) -> bool {
    let at = diagram_start(src, pre).min(src.len());
    let rest = src[at..].trim_start_matches(is_space);
    yaml_header_end(rest.as_bytes()).is_some()
}

/// What a line of the body is to the document's markers.
enum Marker {
    /// `---`, with nothing after it but a comment, or not (`RE_STANDALONE_START`).
    Start { alone: bool },
    /// `...`, likewise.
    End { alone: bool },
}

fn marker(text: &str) -> Option<Marker> {
    let start = text.starts_with("---");
    if !start && !text.starts_with("...") {
        return None;
    }
    let rest = &text[3..];
    if !rest.is_empty() && !rest.starts_with(is_space) {
        return None;
    }
    let after = rest.trim_start_matches(is_space);
    let alone =
        after.is_empty() || (after.starts_with('#') && !after.contains(['\u{2028}', '\u{2029}']));
    Some(if start {
        Marker::Start { alone }
    } else {
        Marker::End { alone }
    })
}

/// A line of the body that is neither blank nor a comment.
struct Line<'a> {
    start: usize,
    text: &'a str,
}

fn content_lines(src: &str, from: usize) -> impl Iterator<Item = Line<'_>> {
    let mut at = from;
    std::iter::from_fn(move || {
        while at < src.len() {
            let start = at;
            let (end, next) = line_at(src, at);
            at = next;
            let text = &src[start..end];
            let trimmed = js_trim(text);
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                return Some(Line { start, text });
            }
        }
        None
    })
}

fn leading_spaces(text: &str) -> &str {
    &text[..text.len() - text.trim_start_matches(' ').len()]
}

fn unindent<'a>(text: &'a str, indent: &str) -> &'a str {
    text.strip_prefix(indent).unwrap_or(text)
}

const EMPTY_BODY: &str = "expected a YAML value, got the end of the text";
const SECOND_DOC: &str = "a YAML diagram holds a single document";
const INLINE_DOC_START: &str = "start the YAML document on the next line after `---`";
const INLINE_DOC_END: &str = "unexpected content after `...`";

/// `prepareBody`: the document in `src[from..]` and the indent of its lines, or the problem of
/// its markers or its indent and where it is.
fn prepare_body(
    src: &str,
    from: usize,
) -> std::result::Result<(Range<usize>, &str), (&'static str, usize)> {
    let empty = (EMPTY_BODY, src.len());
    let mut lines = content_lines(src, from);
    let mut first = lines.next().ok_or(empty)?;
    let marker_indent = leading_spaces(first.text);
    if let Some(Marker::Start { alone }) = marker(unindent(first.text, marker_indent)) {
        if !alone {
            return Err((INLINE_DOC_START, first.start));
        }
        first = lines.next().ok_or(empty)?;
    }
    let start = first.start;
    let indent = leading_spaces(first.text);
    let mut line = Some(first);
    while let Some(l) = line {
        let own = l.text.starts_with(indent);
        // The markers may stand further left than the document.
        let text = if own {
            unindent(l.text, indent)
        } else {
            unindent(l.text, marker_indent)
        };
        let outer = marker_indent.len() < indent.len() && l.text.starts_with(marker_indent);
        match marker(text).filter(|_| own || outer) {
            Some(Marker::Start { .. }) => return Err((SECOND_DOC, l.start)),
            Some(Marker::End { alone: false }) => return Err((INLINE_DOC_END, l.start)),
            Some(Marker::End { alone: true }) => {
                return match lines.next() {
                    Some(after) => Err((SECOND_DOC, after.start)),
                    None if l.start == start => Err(empty),
                    None => Ok((start..l.start, indent)),
                };
            }
            None if !own => return Err(("bad indentation of a mapping entry", l.start)),
            None => {}
        }
        line = lines.next();
    }
    Ok((start..src.len(), indent))
}

/// `isComplexQuestion`: whether the key or value written at `range` is `?`, alone or before a
/// blank: YAML's complex key, which js-yaml's subset reads as text.
fn is_complex_question(src: &str, range: &Range<usize>) -> bool {
    match src[range.clone()].strip_prefix('?') {
        Some("") => src.as_bytes().get(range.end) != Some(&b':'),
        Some(rest) => rest.starts_with(is_space),
        None => false,
    }
}

/// `findAstComplexKey`: where a complex key is, in any node a pair or an item holds.
fn complex_key(src: &str, tree: &Tree) -> Option<usize> {
    let mut stack = vec![tree.root];
    let mut found: Option<usize> = None;
    while let Some(i) = stack.pop() {
        let node = &tree.nodes[i];
        match &node.kind {
            NodeKind::Scalar { style, .. } => {
                if *style == Style::Plain && is_complex_question(src, &node.range) {
                    found = Some(node.range.start);
                }
            }
            NodeKind::Seq(items) => stack.extend(items),
            NodeKind::Map(pairs) => {
                for p in pairs {
                    if is_complex_question(src, &p.key_range) {
                        found = Some(p.key_range.start);
                    }
                    stack.push(p.value);
                }
            }
            NodeKind::Alias { .. } => {}
        }
        if found.is_some() {
            break;
        }
    }
    found
}

/// `buildNode`: the model's values from the YAML nodes.
struct Builder<'a> {
    src: &'a str,
    tree: &'a Tree,
    out: Vec<Node>,
    /// The value made from each collection's node.
    built: HashMap<usize, usize>,
    alias_text: usize,
}

/// A document the builder gives up on.
struct TooMuch(&'static str, usize);

impl Builder<'_> {
    fn scalar(&self, node: usize) -> Val {
        let node = &self.tree.nodes[node];
        let NodeKind::Scalar { value, style } = &node.kind else {
            return Val::Null;
        };
        match value {
            Value::Str(s) if *style == Style::Literal => Val::Lines(s.clone()),
            Value::Str(s) => Val::Str(s.clone()),
            Value::Num(_) => Val::Num(js_trim(&self.src[node.range.clone()]).to_string()),
            Value::Bool(b) => Val::Bool(*b),
            _ => Val::Null,
        }
    }

    fn push(&mut self, path: String, ast: String, value: Val) -> usize {
        self.out.push(Node { path, ast, value });
        self.out.len() - 1
    }

    fn build(
        &mut self,
        node: usize,
        path: String,
        ast: String,
        depth: usize,
    ) -> std::result::Result<usize, TooMuch> {
        let tree = self.tree;
        let at = tree.nodes[node].range.start;
        // The reader's depth holds here but for an alias of a value no row draws.
        if depth > MAX_JSON_DEPTH {
            return Err(TooMuch("the value is nested too deep", at));
        }
        match &tree.nodes[node].kind {
            NodeKind::Scalar { .. } => {
                let value = self.scalar(node);
                Ok(self.push(path, ast, value))
            }
            NodeKind::Alias { name, target } => {
                let target = match &tree.nodes[*target].kind {
                    NodeKind::Scalar { value, .. } => {
                        self.alias_text += value.as_str().map_or(0, str::len);
                        if self.alias_text > MAX_ALIAS_TEXT {
                            return Err(TooMuch("the aliases repeat too much text", at));
                        }
                        AliasTarget::Scalar(Box::new(self.scalar(*target)))
                    }
                    _ => match self.built.get(target) {
                        Some(&value) => AliasTarget::Value(value),
                        // The value of a dropped key, or a key: it is drawn here.
                        None => return self.build(*target, path, ast, depth + 1),
                    },
                };
                let name = name.clone();
                Ok(self.push(path, ast, Val::Alias { name, target }))
            }
            NodeKind::Seq(items) => {
                let value = self.push(path, ast, Val::Array(Vec::new()));
                self.built.insert(node, value);
                let mut out = Vec::with_capacity(items.len());
                for (i, item) in items.iter().enumerate() {
                    let path = index_path(&self.out[value].path, i);
                    let ast = index_path(&self.out[value].ast, i);
                    out.push(self.build(*item, path, ast, depth + 1)?);
                }
                self.out[value].value = Val::Array(out);
                Ok(value)
            }
            NodeKind::Map(pairs) => {
                let value = self.push(path, ast, Val::Object(Vec::new()));
                self.built.insert(node, value);
                let mut out = Vec::with_capacity(pairs.len());
                let mut seen: HashMap<&str, usize> = HashMap::new();
                for pair in pairs {
                    let n = seen.entry(&pair.key).or_insert(0);
                    *n += 1;
                    let path = key_path(&self.out[value].path, &pair.key);
                    let mut ast = key_path(&self.out[value].ast, &pair.key);
                    if *n > 1 {
                        ast = format!("{ast}@{n}");
                    }
                    let child = self.build(pair.value, path, ast, depth + 1)?;
                    out.push((pair.key.clone(), child));
                }
                self.out[value].value = Val::Object(out);
                Ok(value)
            }
        }
    }
}

/// `parseYamlDiagram`: the model of `src`, or its first error.
pub(super) fn parse(src: &str, pre: &Preprocessed) -> Result<JsonModel> {
    let directives: Vec<_> = pre.directives.iter().map(|d| d.range.clone()).collect();
    let header = scan_header(src, pre);
    let at = header.clone().unwrap_or(0..0);
    let (tokens, body) = lex_yaml(src, pre.body_start, &at, &directives);
    let mut p = Parser::new("YAML", src, tokens);
    if header.is_none() {
        let start = diagram_start(src, pre);
        return Err(p.fail_at("the header stands alone on its line", start));
    }
    p.before_yaml_body()?;
    let (range, indent) = prepare_body(src, body).map_err(|(m, at)| p.fail_at(m, at))?;
    let tree = parse_yaml_tree(src, range.start, range.end, indent)
        .map_err(|e| p.fail_at(&e.message, e.at))?;
    if let Some(at) = complex_key(src, &tree) {
        let message = "complex (`?`) mapping keys are not supported";
        return Err(p.fail_at(message, at));
    }
    let mut b = Builder {
        src,
        tree: &tree,
        out: Vec::new(),
        built: HashMap::new(),
        alias_text: 0,
    };
    let root = b
        .build(tree.root, ROOT_PATH.to_string(), ROOT_PATH.to_string(), 0)
        .map_err(|TooMuch(m, at)| -> Error { p.fail_at(m, at) })?;
    p.nodes = b.out;
    Ok(p.model(root, pre))
}
