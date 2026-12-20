//! The treemap lexer and parser. Ports `src/parser/{lexer,parser,convert,normalise}.ts` of
//! `@mermaid-js/diagram-treemap`: the token rules of v12's Chevrotain lexer in its order, then
//! `TREEMAP_KEYWORD (TITLE | ACC_TITLE | ACC_DESCR | Row)* EOF` with line breaks skipped. Every
//! error diagnostic is a rejected source.
//!
//! Known gap: the source view's tag-quote conversion and dropped `;` are not applied; comment
//! lines and directives are.

use std::collections::HashMap;

use super::{TreemapClass, TreemapModel, TreemapNode};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{is_space, Preprocessed};
use crate::v13::diagrams::chart_kit::v12_holes;
use crate::v13::shared::parser::rule::{
    lex, Scanner, TextValues, Tokens, ACC_DESCR, ACC_TITLE, EOF, FIRST_DIAGRAM_KIND, NEWLINE, TITLE,
};
use crate::Result;

const KEYWORD: u16 = FIRST_DIAGRAM_KIND;
const CLASS_DEF: u16 = FIRST_DIAGRAM_KIND + 1;
const STYLE_SEPARATOR: u16 = FIRST_DIAGRAM_KIND + 2;
const SEPARATOR: u16 = FIRST_DIAGRAM_KIND + 3;
const COMMA: u16 = FIRST_DIAGRAM_KIND + 4;
const INDENTATION: u16 = FIRST_DIAGRAM_KIND + 5;
const ID: u16 = FIRST_DIAGRAM_KIND + 6;
const NUMBER: u16 = FIRST_DIAGRAM_KIND + 7;
const STRING: u16 = FIRST_DIAGRAM_KIND + 8;
/// Text no rule matches (`Kind.Error`).
const BAD: u16 = FIRST_DIAGRAM_KIND + 9;
/// A span v12 removed, or a `%%` comment.
const TRIVIA: u16 = FIRST_DIAGRAM_KIND + 10;

fn is_id_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_number_char(b: u8) -> bool {
    b.is_ascii_digit() || matches!(b, b'_' | b'.' | b',')
}

/// After `classDef`: `\s+([a-zA-Z_][a-zA-Z0-9_]+)(?:\s+([^;\r\n]*))?(?:;)?`.
fn class_def(s: &Scanner<'_>, r: usize) -> Option<usize> {
    let b = s.text.as_bytes();
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let name = s.spaces(r);
    if name == r || !is_id_start(at(name)) || !is_word(at(name + 1)) {
        return None;
    }
    let mut e = name + 2;
    while is_word(at(e)) {
        e += 1;
    }
    let styles = s.spaces(e);
    if styles > e {
        e = styles;
        while e < b.len() && !matches!(b[e], b';' | b'\n' | b'\r') {
            e += 1;
        }
    }
    if at(e) == b';' {
        e += 1;
    }
    Some(e)
}

/// `TreemapLexer.scan`.
fn scan(s: &Scanner<'_>, p: usize, holes: &[(usize, usize)]) -> Option<(u16, usize)> {
    let h = holes.partition_point(|h| h.0 < p);
    if let Some(h) = holes.get(h).filter(|h| h.0 == p) {
        return Some((TRIVIA, h.1.max(p + 1)));
    }
    let b = s.text.as_bytes();
    let c = b[p];
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    match c {
        b'"' | b'\'' => Some(match s.text[p + 1..].find(c as char) {
            Some(i) => (STRING, p + 1 + i + 1),
            None => (BAD, p + 1),
        }),
        b' ' | b'\t' => {
            let q = s.blanks(p);
            if matches!(at(q), b'a' | b't') {
                if let Some(m) = s.accessibility(q) {
                    return Some(m);
                }
            }
            Some((INDENTATION, q))
        }
        b',' => Some((COMMA, p + 1)),
        b':' => Some(if at(p + 1) == b':' && at(p + 2) == b':' {
            (STYLE_SEPARATOR, p + 3)
        } else {
            (SEPARATOR, p + 1)
        }),
        b'\n' | b'\r' => None,
        b'0'..=b'9' | b'.' => {
            let mut j = p + 1;
            while is_number_char(at(j)) {
                j += 1;
            }
            Some((NUMBER, j))
        }
        b'%' if at(p + 1) == b'%' => {
            let mut j = p + 2;
            while j < b.len() && !matches!(b[j], b'\n' | b'\r') {
                j += 1;
            }
            Some((TRIVIA, j))
        }
        _ if is_id_start(c) => {
            if matches!(c, b'a' | b't') {
                if let Some(m) = s.accessibility(p) {
                    return Some(m);
                }
                if c == b't' && s.text[p..].starts_with("treemap") {
                    let len = if s.text[p..].starts_with("treemap-beta") {
                        12
                    } else {
                        7
                    };
                    return Some((KEYWORD, p + len));
                }
            } else if c == b'c' && s.text[p..].starts_with("classDef") {
                if let Some(e) = class_def(s, p + 8) {
                    return Some((CLASS_DEF, e));
                }
            }
            let mut j = p + 1;
            while is_word(at(j)) {
                j += 1;
            }
            Some((ID, j))
        }
        _ => {
            // One character (a whole UTF-8 sequence).
            let len = s.text[p..].chars().next().map_or(1, char::len_utf8);
            Some((BAD, p + len))
        }
    }
}

/// `markdownName`.
fn markdown_name(image: &str) -> bool {
    let b = image.as_bytes();
    let n = b.len();
    n >= 4
        && b[0] == b'"'
        && b[1] == b'`'
        && b[n - 1] == b'"'
        && b[n - 2] == b'`'
        && image[2..].find('`') == Some(n - 4)
}

/// `numberValue`: `parseFloat` with every comma removed.
fn number_value(image: &str) -> f64 {
    let s: String = image.chars().filter(|&c| c != ',').collect();
    parse_float(&s)
}

/// JavaScript's `parseFloat` on `[0-9_.]*`: the longest decimal prefix.
fn parse_float(s: &str) -> f64 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int = i;
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > i + 1 || int > 0 {
            i = j;
        }
    }
    let head = &s[..i];
    if head.is_empty() || head == "." {
        return f64::NAN;
    }
    head.parse::<f64>().unwrap_or(f64::NAN)
}

/// `classDefParts`: the name, and the styles (absent when empty).
fn class_def_parts(image: &str) -> (String, Option<String>) {
    let b = image.as_bytes();
    let n = b.len();
    let mut i = 8.min(n);
    let space = |i: usize| image[i..].chars().next().is_some_and(is_space);
    while i < n && space(i) {
        i += image[i..].chars().next().map_or(1, char::len_utf8);
    }
    let name_at = i;
    while i < n && is_word(b[i]) {
        i += 1;
    }
    let name = image[name_at..i].to_string();
    let gap = i;
    while i < n && space(i) {
        i += image[i..].chars().next().map_or(1, char::len_utf8);
    }
    if i == gap {
        return (name, None);
    }
    let from = i;
    while i < n && !matches!(b[i], b';' | b'\n' | b'\r') {
        i += 1;
    }
    let styles = &image[from..i];
    (name, (!styles.is_empty()).then(|| styles.to_string()))
}

/// `splitStyles`: `\,` is a comma, `,` and `;` separate; `#name;` entities read whole.
fn split_styles(text: &str) -> Vec<String> {
    let mut styles = Vec::new();
    let mut current = String::new();
    let b = text.as_bytes();
    let n = b.len();
    let mut i = 0;
    while i < n {
        let c = b[i];
        if c == b'#' {
            let mut j = i + 1;
            while j < n && is_word(b[j]) {
                j += 1;
            }
            if j > i + 1 && j < n && b[j] == b';' {
                let name = &text[i + 1..j];
                if name.bytes().all(|d| d.is_ascii_digit()) {
                    current.push_str(&format!("&#{name};"));
                } else {
                    current.push_str(&format!("&{name};"));
                }
                i = j + 1;
                continue;
            }
        }
        if c == b'\\' && i + 1 < n && b[i + 1] == b',' {
            current.push(',');
            i += 2;
        } else if c == b',' || c == b';' {
            styles.push(std::mem::take(&mut current));
            i += 1;
        } else {
            let len = text[i..].chars().next().map_or(1, char::len_utf8);
            current.push_str(&text[i..i + len]);
            i += len;
        }
    }
    styles.push(current);
    styles
}

/// `idEscaper('%/@')`.
fn escape_name(name: &str) -> String {
    if !name.contains(['%', '/', '@']) {
        return name.to_string();
    }
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '/' => out.push_str("%2F"),
            '@' => out.push_str("%40"),
            _ => out.push(c),
        }
    }
    out
}

/// A parsed row (`TreemapRowNode`).
struct Row {
    section: bool,
    name: String,
    markdown: bool,
    value: Option<f64>,
    class_selector: Option<String>,
    indent: usize,
}

/// `parseTreemap`, then `normalise`.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<TreemapModel> {
    let holes = v12_holes(src, pre);
    let tokens = lex(src, pre.body_start.min(src.len()), |s, p| {
        scan(s, p, &holes)
    })
    .map_err(|at| syntax_error(src, at, "Unexpected character"))?;
    // v12 trimmed the leading white space (after cutting comment lines) before lexing.
    let tokens: Vec<_> = tokens
        .into_iter()
        .filter(|t| t.kind != NEWLINE && t.kind != TRIVIA)
        .skip_while(|t| t.kind == INDENTATION)
        .collect();
    let mut t = Tokens::new(src, tokens);
    let fail = |t: &Tokens<'_>, what: &str| {
        let tok = t.token();
        let found = if tok.kind == EOF {
            "the end of the text".to_string()
        } else {
            format!("`{}`", t.raw(t.i))
        };
        Err(syntax_error(
            src,
            tok.start,
            format!("Expected {what}, found {found}"),
        ))
    };
    if t.accept(KEYWORD).is_none() {
        return fail(&t, "`treemap`");
    }
    let mut texts = TextValues::default();
    let mut title_ast: Option<String> = None;
    let mut rows: Vec<Row> = Vec::new();
    let mut class_defs: Vec<(String, Vec<String>)> = Vec::new();
    loop {
        let k = t.kind();
        if k == EOF {
            break;
        }
        if matches!(k, TITLE | ACC_TITLE | ACC_DESCR) {
            let j = t.i;
            t.i += 1;
            texts.read(&t, j);
            let word = match k {
                TITLE => "title",
                ACC_TITLE => "accTitle",
                _ => "accDescr",
            };
            let id = t.id(word);
            if k == TITLE {
                title_ast = Some(id);
            }
            continue;
        }
        let mut indent = 0;
        if let Some(j) = t.accept(INDENTATION) {
            indent = t.raw(j).len();
        }
        match t.kind() {
            CLASS_DEF => {
                let j = t.i;
                t.i += 1;
                let image = t.raw(j).replace("\r\n", "\n").replace('\r', "\n");
                let (name, styles) = class_def_parts(&image);
                t.id(&format!("classDef:{name}"));
                class_defs.push((name, split_styles(styles.as_deref().unwrap_or(""))));
            }
            STRING => {
                let s = t.i;
                t.i += 1;
                let image = t.raw(s);
                let name = image[1..image.len() - 1].to_string();
                let mut j = t.i;
                if t.tokens.get(j).map(|x| x.kind) == Some(INDENTATION) {
                    j += 1;
                }
                let leaf = matches!(t.tokens.get(j).map(|x| x.kind), Some(SEPARATOR | COMMA));
                let mut value = None;
                if leaf {
                    t.i = j + 1;
                    t.accept(INDENTATION);
                    let Some(v) = t.accept(NUMBER) else {
                        return fail(&t, "a value such as `42` or `3.5`");
                    };
                    value = Some(number_value(t.raw(v)));
                }
                let mut class_selector = None;
                if t.accept(STYLE_SEPARATOR).is_some() {
                    let Some(c) = t.accept(ID) else {
                        return fail(&t, "a class name such as `important`");
                    };
                    class_selector = Some(t.raw(c).to_string());
                }
                rows.push(Row {
                    section: !leaf,
                    name,
                    markdown: markdown_name(image),
                    value,
                    class_selector,
                    indent,
                });
                if rows.len() > limits.max_nodes {
                    return Err(limit_error(format!(
                        "The diagram has more than {} sections and leaves, the limit.",
                        limits.max_nodes
                    )));
                }
            }
            _ => return fail(&t, "a name in quotes (`\"Root\"`) or `classDef`"),
        }
    }
    normalise(rows, class_defs, texts, title_ast, pre, limits)
}

/// `normalise`: `buildTree`, the classes and the texts.
fn normalise(
    rows: Vec<Row>,
    class_defs: Vec<(String, Vec<String>)>,
    texts: TextValues,
    title_ast: Option<String>,
    pre: &Preprocessed,
    limits: &Limits,
) -> Result<TreemapModel> {
    let mut m = TreemapModel::default();
    // (node, indent, path)
    let mut stack: Vec<(usize, usize, String)> = Vec::new();
    let mut paths: HashMap<String, u32> = HashMap::new();
    let mut deep: Option<usize> = None;
    for row in rows {
        while stack.last().is_some_and(|s| s.1 >= row.indent) {
            stack.pop();
        }
        let escaped = escape_name(&row.name);
        let path = match stack.last() {
            Some(p) => format!("{}/{escaped}", p.2),
            None => escaped,
        };
        let n = paths.entry(path.clone()).or_insert(0);
        *n += 1;
        let ast_id = if *n == 1 {
            format!("node:{path}")
        } else {
            format!("node:{path}@{n}")
        };
        let depth = stack.len();
        if deep.is_none() && depth > limits.max_depth {
            deep = Some(depth);
        }
        let index = m.nodes.len();
        m.nodes.push(TreemapNode {
            section: row.section,
            name: row.name,
            markdown: row.markdown,
            value: row.value,
            class_selector: row.class_selector,
            children: Vec::new(),
            ast_id,
        });
        match stack.last() {
            Some(p) => m.nodes[p.0].children.push(index),
            None => m.roots.push(index),
        }
        if row.section {
            stack.push((index, row.indent, path));
        }
    }
    if let Some(depth) = deep {
        return Err(limit_error(format!(
            "The diagram is nested {depth} deep here, over the limit of {}.",
            limits.max_depth
        )));
    }
    for (name, styles) in class_defs {
        match m.classes.iter_mut().find(|c| c.name == name) {
            Some(c) => c.styles.extend(styles),
            None => m.classes.push(TreemapClass { name, styles }),
        }
    }
    if !texts.title.is_empty() {
        m.title = Some(texts.title.clone());
        m.title_ast_id = title_ast;
    } else {
        m.title = pre
            .front_matter
            .as_ref()
            .and_then(|f| f.title.clone())
            .filter(|t| !t.is_empty());
    }
    m.acc_title = texts.acc_title;
    m.acc_descr = texts.acc_descr;
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_values() {
        assert_eq!(number_value("1,234.5"), 1234.5);
        assert!(number_value(".").is_nan());
        assert_eq!(number_value("1_000"), 1.0);
        assert_eq!(number_value("1.2.3"), 1.2);
        assert_eq!(number_value(".5"), 0.5);
        assert!(markdown_name("\"`a`\""));
        assert!(!markdown_name("\"`a`b`\""));
        assert_eq!(
            split_styles("fill:#f9f;color:red\\,x"),
            vec!["fill:&f9f;color:red,x".to_string()]
        );
        assert_eq!(
            split_styles("fill:red,color:blue"),
            vec!["fill:red".to_string(), "color:blue".to_string()]
        );
    }
}
