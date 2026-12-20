//! The packet parser. Ports `src/parser/lexer.ts`, `src/parser/parser.ts` and
//! `src/normalise.ts` of `@mermaid-js/diagram-packet`.
//!
//! Every error diagnostic of the TypeScript parser (syntax, and v12's `populate` checks) is a
//! rejected source here.

use super::{packet_config, PacketField, PacketModel, PacketPiece};
use crate::v13::core::config::Map;
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::js_number;
use crate::v13::diagrams::chart_kit::js_number_of;
use crate::v13::shared::parser::common_values::{is_markdown_string, unquote};
use crate::v13::shared::parser::rule::{
    self, Scanner, TextValues, Tokens, EOF, FIRST_DIAGRAM_KIND, NEWLINE,
};
use crate::Result;

const PACKET_BETA: u16 = FIRST_DIAGRAM_KIND;
const PACKET: u16 = FIRST_DIAGRAM_KIND + 1;
const DASH: u16 = FIRST_DIAGRAM_KIND + 2;
const PLUS: u16 = FIRST_DIAGRAM_KIND + 3;
const COLON: u16 = FIRST_DIAGRAM_KIND + 4;
const INT: u16 = FIRST_DIAGRAM_KIND + 8;
const STRING: u16 = FIRST_DIAGRAM_KIND + 9;

/// v12's `maxPacketSize`.
const MAX_PACKET_ROWS: usize = 10_000;

/// INT: `0|[1-9][0-9]*(?!\.)`.
fn int(s: &Scanner<'_>, p: usize) -> Option<usize> {
    let b = s.text.as_bytes();
    if b[p] == b'0' {
        return Some(p + 1);
    }
    let d = s.digits(p + 1);
    if b.get(d) != Some(&b'.') {
        return Some(d);
    }
    (d - p >= 2).then(|| d - 1)
}

fn scan(s: &Scanner<'_>, p: usize) -> Option<(u16, usize)> {
    let c = s.text.as_bytes()[p];
    if s.text[p..].starts_with("packet-beta") {
        return Some((PACKET_BETA, p + 11));
    }
    if let Some(e) = s.keyword("packet", p) {
        return Some((PACKET, e));
    }
    match c {
        // `-`, unless its longer alternative YAML matches (left to the trivia).
        b'-' => {
            return match s.trivia(p) {
                Some((false, _)) => None,
                _ => Some((DASH, p + 1)),
            }
        }
        b'+' => return Some((PLUS, p + 1)),
        b':' => return Some((COLON, p + 1)),
        b'0'..=b'9' => return int(s, p).map(|e| (INT, e)),
        b'"' | b'\'' => return s.string(p).map(|e| (STRING, e)),
        _ => {}
    }
    s.accessibility(p)
}

/// `RowSplitter`.
struct RowSplitter {
    bits_per_row: f64,
    fields: Vec<PacketField>,
    done: Vec<Vec<PacketPiece>>,
    word: Vec<PacketPiece>,
    row: f64,
}

impl RowSplitter {
    /// `add`: whether any piece of the field was placed.
    fn add(&mut self, field: PacketField) {
        let index = self.fields.len();
        let bpr = self.bits_per_row;
        let mut start = field.start;
        let mut placed = false;
        loop {
            if self.done.len() >= MAX_PACKET_ROWS {
                break;
            }
            let row_end = self.row * bpr - 1.0;
            let end = field.end.min(row_end);
            self.word.push(PacketPiece {
                field: index,
                start,
                end,
            });
            placed = true;
            if end == row_end {
                self.done.push(std::mem::take(&mut self.word));
                self.row += 1.0;
            }
            if end == field.end {
                break;
            }
            start = end + 1.0;
        }
        if placed {
            self.fields.push(field);
        }
    }
}

/// `parsePacket`.
pub(crate) fn parse(
    src: &str,
    pre: &Preprocessed,
    config: &Map,
    limits: &Limits,
) -> Result<PacketModel> {
    let tokens = rule::lex(src, pre.body_start, scan)
        .map_err(|at| syntax_error(src, at, "Unexpected character in a packet diagram"))?;
    let mut t = Tokens::new(src, tokens);
    let fail =
        |t: &Tokens<'_>| syntax_error(src, t.token().start, "Unexpected token in a packet diagram");
    t.skip_newlines();
    if t.accept(PACKET).is_none() && t.accept(PACKET_BETA).is_none() {
        return Err(fail(&t));
    }
    let bits_per_row = packet_config(config).bits_per_row;
    let mut rows = RowSplitter {
        bits_per_row,
        fields: Vec::new(),
        done: Vec::new(),
        word: Vec::new(),
        row: 1.0,
    };
    let mut texts = TextValues::default();
    let mut last_bit = -1.0f64;
    let mut count = 0usize;
    loop {
        match t.kind() {
            EOF => break,
            NEWLINE => t.i += 1,
            INT | PLUS => {
                let at = t.token().start;
                // `INT ("-" INT)? | "+" INT`
                let (s, e, bits) = if t.accept(PLUS).is_some() {
                    let n = t.accept(INT).ok_or_else(|| fail(&t))?;
                    (None, None, Some(js_number_of(t.raw(n))))
                } else {
                    let s = js_number_of(t.raw(t.i));
                    t.i += 1;
                    if t.kind() == INT {
                        return Err(fail(&t));
                    }
                    if t.accept(DASH).is_some() {
                        let e = t.accept(INT).ok_or_else(|| fail(&t))?;
                        (Some(s), Some(js_number_of(t.raw(e))), None)
                    } else {
                        (Some(s), None, None)
                    }
                };
                // v12's `populate` checks.
                if let (Some(s), Some(e)) = (s, e) {
                    if e < s {
                        return Err(syntax_error(
                            src,
                            at,
                            format!(
                                "Packet block {} - {} is invalid. End must be greater than start.",
                                js_number(s),
                                js_number(e)
                            ),
                        ));
                    }
                }
                let next = last_bit + 1.0;
                let start = s.unwrap_or(next);
                let end = e.unwrap_or(start + bits.unwrap_or(1.0) - 1.0);
                if bits == Some(0.0) {
                    return Err(syntax_error(
                        src,
                        at,
                        format!(
                            "Packet block {} is invalid. Cannot have a zero bit field.",
                            js_number(start)
                        ),
                    ));
                }
                last_bit = end;
                if start != next {
                    return Err(syntax_error(
                        src,
                        at,
                        format!(
                            "Packet block {} - {} is not contiguous. It should start from {}.",
                            js_number(start),
                            js_number(e.unwrap_or(start)),
                            js_number(next)
                        ),
                    ));
                }
                t.accept(COLON).ok_or_else(|| fail(&t))?;
                let sj = t.accept(STRING).ok_or_else(|| fail(&t))?;
                let image = t.raw(sj);
                let ast_id = t.id(&format!("field:{}-{}", js_number(start), js_number(end)));
                rows.add(PacketField {
                    start,
                    end,
                    label: unquote(image),
                    markdown: is_markdown_string(image),
                    ast_id,
                });
                count += 1;
                if count > limits.max_nodes {
                    return Err(limit_error(format!(
                        "The diagram has more than {} fields.",
                        limits.max_nodes
                    )));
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
    let mut done = rows.done;
    if !rows.word.is_empty() {
        done.push(rows.word);
    }
    Ok(PacketModel {
        fields: rows.fields,
        rows: done,
        bits_per_row,
        title: texts.title(pre),
        acc_title: texts.acc_title,
        acc_descr: texts.acc_descr,
    })
}
