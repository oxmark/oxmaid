//! The pie parser. Ports `src/parser/lexer.ts` and `src/parser/parser.ts` of
//! `@mermaid-js/diagram-pie`.

use std::collections::HashSet;

use super::{PieModel, PieSection};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::shared::parser::common_values::{is_markdown_string, unquote};
use crate::v13::shared::parser::rule::{
    self, escape_id, Scanner, TextValues, Tokens, EOF, FIRST_DIAGRAM_KIND, NEWLINE,
};
use crate::Result;

const SHOW_DATA: u16 = FIRST_DIAGRAM_KIND;
const PIE: u16 = FIRST_DIAGRAM_KIND + 1;
const COLON: u16 = FIRST_DIAGRAM_KIND + 2;
const NUMBER: u16 = FIRST_DIAGRAM_KIND + 3;
const STRING: u16 = FIRST_DIAGRAM_KIND + 4;

/// `PieLexer.number`: `-?(0|[1-9][0-9]*)(\.[0-9]+)?`, as Langium's longest match leaves it.
fn number(s: &Scanner<'_>, p: usize) -> Option<usize> {
    let b = s.text.as_bytes();
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let st = if at(p) == b'-' { p + 1 } else { p };
    if !at(st).is_ascii_digit() {
        return None;
    }
    let d = s.digits(st);
    if at(d) == b'.' && at(d + 1).is_ascii_digit() {
        let f = s.digits(d + 1);
        if at(f) != b'.' {
            return Some(f);
        }
        if f - (d + 1) >= 2 {
            return Some(f - 1);
        }
    }
    if at(st) == b'0' {
        return if at(st + 1) == b'.' {
            None
        } else {
            Some(st + 1)
        };
    }
    if at(d) != b'.' {
        return Some(d);
    }
    (d - st >= 2).then(|| d - 1)
}

fn scan(s: &Scanner<'_>, p: usize) -> Option<(u16, usize)> {
    let c = s.text.as_bytes()[p];
    if let Some(e) = s.keyword("showData", p) {
        return Some((SHOW_DATA, e));
    }
    if let Some(e) = s.keyword("pie", p) {
        return Some((PIE, e));
    }
    if c == b':' {
        return Some((COLON, p + 1));
    }
    if c == b'-' || c.is_ascii_digit() {
        if let Some(e) = number(s, p) {
            return Some((NUMBER, e));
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

/// `parsePie`.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<PieModel> {
    let tokens = rule::lex(src, pre.body_start, scan)
        .map_err(|at| syntax_error(src, at, "Unexpected text in a pie chart"))?;
    let mut t = Tokens::new(src, tokens);
    let fail =
        |t: &Tokens<'_>| syntax_error(src, t.token().start, "Unexpected token in a pie chart");
    t.skip_newlines();
    t.accept(PIE).ok_or_else(|| fail(&t))?;
    let show_data = t.accept(SHOW_DATA).is_some();
    let mut texts = TextValues::default();
    let mut sections: Vec<PieSection> = Vec::new();
    let mut labels: HashSet<String> = HashSet::new();
    let mut slices = 0usize;
    loop {
        match t.kind() {
            EOF => break,
            NEWLINE => t.i += 1,
            STRING => {
                let s = t.i;
                t.i += 1;
                t.accept(COLON).ok_or_else(|| fail(&t))?;
                let v = t.accept(NUMBER).ok_or_else(|| fail(&t))?;
                let raw = t.raw(s);
                let label = unquote(raw);
                let value: f64 = t.raw(v).parse().unwrap_or(f64::NAN);
                let id = t.id(&format!("slice:{}", escape_id(&label)));
                slices += 1;
                if slices > limits.max_nodes {
                    return Err(limit_error(format!(
                        "The diagram has more than {} sections.",
                        limits.max_nodes
                    )));
                }
                if value < 0.0 {
                    return Err(syntax_error(
                        src,
                        t.tokens[v].start,
                        format!(
                            "\"{label}\" has invalid value: {}. Negative values are not allowed in pie charts. All slice values must be >= 0.",
                            crate::v13::core::svg::js_number(value)
                        ),
                    ));
                }
                if value.is_finite() && !labels.contains(&label) {
                    labels.insert(label.clone());
                    sections.push(PieSection {
                        markdown: is_markdown_string(raw),
                        label,
                        value,
                        ast_id: id,
                    });
                }
                if !t.line_end() {
                    return Err(fail(&t));
                }
            }
            _ => {
                let j = t.i;
                if !texts.read(&t, j) {
                    return Err(fail(&t));
                }
                t.i += 1;
                if !t.line_end() {
                    return Err(fail(&t));
                }
            }
        }
    }
    Ok(PieModel {
        show_data,
        sections,
        title: texts.title(pre),
        acc_title: texts.acc_title,
        acc_descr: texts.acc_descr,
    })
}
