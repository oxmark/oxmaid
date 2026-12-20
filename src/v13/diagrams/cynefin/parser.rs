//! The cynefin parser. Ports `src/parser/lexer.ts`, `src/parser/tokens.ts` and
//! `src/parser/parser.ts` of `@mermaid-js/diagram-cynefin`.

use std::collections::HashMap;

use super::{CynefinDomain, CynefinItem, CynefinModel, CynefinTransition, Domain, DOMAIN_NAMES};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::shared::parser::common_values::{is_markdown_string, unquote};
use crate::v13::shared::parser::rule::{
    self, escape_id, Scanner, TextValues, Tokens, ACC_DESCR, ACC_TITLE, EOF, FIRST_DIAGRAM_KIND,
    NEWLINE, TITLE,
};
use crate::Result;

const HEADER_COLON: u16 = FIRST_DIAGRAM_KIND;
const HEADER: u16 = FIRST_DIAGRAM_KIND + 1;
const ARROW: u16 = FIRST_DIAGRAM_KIND + 2;
const COLON: u16 = FIRST_DIAGRAM_KIND + 3;
const DOMAIN: u16 = FIRST_DIAGRAM_KIND + 4;
const STRING: u16 = FIRST_DIAGRAM_KIND + 5;

/// `cynefin(?:-beta)?:`, else `cynefin(?:-beta)?` before a blank, `%%` or the end.
fn header(s: &Scanner<'_>, p: usize) -> Option<(u16, usize)> {
    let b = s.text.as_bytes();
    for h in ["cynefin-beta", "cynefin"] {
        if !s.text[p..].starts_with(h) {
            continue;
        }
        let q = p + h.len();
        if b.get(q) == Some(&b':') {
            return Some((HEADER_COLON, q + 1));
        }
        if s.boundary(q) {
            return Some((HEADER, q));
        }
    }
    None
}

fn scan(s: &Scanner<'_>, p: usize) -> Option<(u16, usize)> {
    let c = s.text.as_bytes()[p];
    if c == b'c' {
        if let Some(t) = header(s, p) {
            return Some(t);
        }
    }
    if c == b'-' && s.text[p..].starts_with("-->") {
        return Some((ARROW, p + 3));
    }
    if c == b':' {
        return Some((COLON, p + 1));
    }
    if c == b'c' {
        if let Some(n) = DOMAIN_NAMES.iter().find(|n| s.text[p..].starts_with(*n)) {
            return Some((DOMAIN, p + n.len()));
        }
    }
    if let Some(t) = s.accessibility(p) {
        return Some(t);
    }
    if c == b'"' || c == b'\'' {
        return s.string(p).map(|e| (STRING, e));
    }
    None
}

fn domain_of(raw: &str) -> Domain {
    DOMAIN_NAMES.iter().position(|n| *n == raw).unwrap_or(0)
}

/// `parseCynefin`.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<CynefinModel> {
    let tokens = rule::lex(src, pre.body_start, scan)
        .map_err(|at| syntax_error(src, at, "Unexpected character in a cynefin diagram"))?;
    let mut t = Tokens::new(src, tokens);
    let fail = |t: &Tokens<'_>| {
        syntax_error(
            src,
            t.token().start,
            "Unexpected token in a cynefin diagram",
        )
    };
    t.skip_newlines();
    if !matches!(t.kind(), HEADER | HEADER_COLON) {
        return Err(fail(&t));
    }
    t.i += 1;
    let mut texts = TextValues::default();
    // Each name's blocks, in the order of its first block: (name, last block's ast, items).
    let mut blocks: Vec<(Domain, String, Vec<CynefinItem>)> = Vec::new();
    let mut transitions = Vec::new();
    let mut edge_ids: HashMap<String, u32> = HashMap::new();
    let (mut item_count, mut transition_count) = (0usize, 0usize);
    loop {
        match t.kind() {
            EOF => break,
            NEWLINE => t.i += 1,
            DOMAIN if t.tokens.get(t.i + 1).is_some_and(|n| n.kind == ARROW) => {
                let from = domain_of(t.raw(t.i));
                t.i += 2;
                let to_tok = t.accept(DOMAIN).ok_or_else(|| fail(&t))?;
                let to = domain_of(t.raw(to_tok));
                let mut label = None;
                let mut markdown = false;
                if t.accept(COLON).is_some() {
                    let l = t.accept(STRING).ok_or_else(|| fail(&t))?;
                    let raw = t.raw(l);
                    label = Some(unquote(raw));
                    markdown = is_markdown_string(raw);
                }
                let base = format!("t:{}>{}", DOMAIN_NAMES[from], DOMAIN_NAMES[to]);
                let n = edge_ids.entry(base.clone()).or_insert(0);
                *n += 1;
                let ast = if *n == 1 { base } else { format!("{base}#{n}") };
                transition_count += 1;
                if transition_count > limits.max_edges {
                    return Err(limit_error(format!(
                        "The diagram has more than {} transitions.",
                        limits.max_edges
                    )));
                }
                if from != to {
                    transitions.push(CynefinTransition {
                        from,
                        to,
                        markdown: markdown && label.as_deref().is_some_and(|l| !l.is_empty()),
                        label: label.filter(|l| !l.is_empty()),
                        ast,
                    });
                }
                if !t.line_end() {
                    return Err(fail(&t));
                }
            }
            DOMAIN => {
                let name = domain_of(t.raw(t.i));
                t.i += 1;
                let base = format!("d:{}", DOMAIN_NAMES[name]);
                let ast = t.id(&base);
                let mut items = Vec::new();
                loop {
                    let mut j = t.i;
                    while t.tokens.get(j).is_some_and(|k| k.kind == NEWLINE) {
                        j += 1;
                    }
                    if t.tokens.get(j).is_none_or(|k| k.kind != STRING) {
                        break;
                    }
                    t.i = j + 1;
                    let raw = t.raw(j);
                    let label = unquote(raw);
                    let id = t.id(&format!("i:{}/{}", DOMAIN_NAMES[name], escape_id(&label)));
                    item_count += 1;
                    if item_count > limits.max_nodes {
                        return Err(limit_error(format!(
                            "The diagram has more than {} items.",
                            limits.max_nodes
                        )));
                    }
                    items.push(CynefinItem {
                        markdown: is_markdown_string(raw),
                        label,
                        ast: id,
                    });
                }
                match blocks.iter_mut().find(|b| b.0 == name) {
                    Some(b) => {
                        b.1 = ast;
                        b.2 = items;
                    }
                    None => blocks.push((name, ast, items)),
                }
            }
            TITLE | ACC_TITLE | ACC_DESCR => {
                let j = t.i;
                texts.read(&t, j);
                t.i += 1;
                if !t.line_end() {
                    return Err(fail(&t));
                }
            }
            _ => return Err(fail(&t)),
        }
    }
    Ok(CynefinModel {
        domains: blocks
            .into_iter()
            .map(|(name, ast, items)| CynefinDomain { name, ast, items })
            .collect(),
        transitions,
        title: texts.title(pre),
        acc_title: texts.acc_title,
        acc_descr: texts.acc_descr,
    })
}
