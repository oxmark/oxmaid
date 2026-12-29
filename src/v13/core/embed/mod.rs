//! Embedded diagrams: a `mermaid <id>["Title"] { … }` block in a flowchart or a state diagram
//! holds another diagram, drawn inside the host's node.
//!
//! The host's parser lists its blocks ([`EmbeddedBlock`]); `crate::v13` parses and draws each
//! one (`mermaid-base/src/block-pass.ts`), then the host draws what it gets ([`Embed`]).
//! This module ports what both sides share: `core/src/parser-kit/{embed-block,embed-body}.ts`
//! here, the open frame (`core/src/svg/framed.ts`) in [`framed`] and the folded box
//! (`core/src/svg/folded.ts`) in [`folded`].

pub(crate) mod folded;
pub(crate) mod framed;

use crate::v13::core::ascii::cell_width;
use crate::v13::core::svg::style::is_js_space;
use crate::Error;

/// How deep blocks may nest: a block in the host is level 1 (`MAX_BLOCK_DEPTH`).
pub(crate) const MAX_BLOCK_DEPTH: usize = 4;

/// `EmbeddedBlock`: a block a parse found.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EmbeddedBlock {
    pub id: String,
    /// Where its body is in the host's text, from the line after the opener to its closing line.
    pub start: usize,
    pub end: usize,
    /// Folded (`id@{ view: collapsed }`): drawn without its diagram, which is never parsed.
    pub folded: bool,
}

/// What a host's node gets for a block (`ctx.embed`, `ctx.foldedType`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Embed {
    /// The inner diagram's root `<svg>`.
    Open(Drawn),
    /// The inner diagram as text.
    Text(DrawnText),
    /// A folded block's diagram type.
    Folded(String),
}

/// `EmbeddedDiagram`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Drawn {
    pub svg: String,
    pub width: f64,
    pub height: f64,
}

impl Drawn {
    /// A finished diagram and its size, read from its `viewBox` (`VIEW_BOX` of `drawDiagram`).
    pub(crate) fn new(svg: String) -> Drawn {
        let size = svg
            .split_once(" viewBox=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(view_box, _)| {
                let mut n = view_box
                    .split(' ')
                    .skip(2)
                    .map(|n| n.parse().unwrap_or(0.0));
                (n.next().unwrap_or(0.0), n.next().unwrap_or(0.0))
            });
        let (width, height) = size.unwrap_or((0.0, 0.0));
        Drawn { svg, width, height }
    }
}

/// `EmbeddedText`: an inner diagram drawn as text, and its size in cells.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DrawnText {
    pub text: String,
    pub columns: i64,
    pub rows: i64,
}

impl DrawnText {
    pub(crate) fn new(text: String) -> DrawnText {
        let lines = || text.split('\n').filter(|_| !text.is_empty());
        DrawnText {
            columns: lines().map(cell_width).max().unwrap_or(0),
            rows: lines().count() as i64,
            text,
        }
    }
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// `closingLine`: the start of the line whose `}` closes the block whose body starts at line
/// `s`, or `None` when the text ends first. A line ending in `{` opens a level, a line starting
/// with `}` closes one; braces in `"…"` strings never count.
pub(crate) fn closing_line(text: &[u8], s: usize, end: usize) -> Option<usize> {
    let mut depth = 1;
    let mut line = s;
    while line < end {
        let len = text[line..end]
            .iter()
            .position(|c| matches!(c, b'\n' | b'\r'))
            .unwrap_or(end - line);
        let e = line + len;
        let a = line
            + text[line..e]
                .iter()
                .position(|&c| !is_blank(c))
                .unwrap_or(len);
        if a < e && text[a] == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(line);
            }
        }
        if ends_in_brace(&text[a..e]) {
            depth += 1;
        }
        line = e + if text[e..end].starts_with(b"\r\n") {
            2
        } else {
            1
        };
    }
    None
}

/// `endsInBrace`: whether `line` ends in a `{` outside a `"…"` string.
fn ends_in_brace(line: &[u8]) -> bool {
    let last = line.iter().rposition(|&c| !is_blank(c));
    last.is_some_and(|k| {
        line[k] == b'{' && line[..k].iter().filter(|&&c| c == b'"').count() % 2 == 0
    })
}

/// `indentOf`: the spaces and tabs a line starts with.
fn indent_of(line: &str) -> usize {
    line.bytes().take_while(|&c| is_blank(c)).count()
}

/// The indentation common to the non-blank lines of `written`.
fn common_indent(written: &str) -> usize {
    written
        .split('\n')
        .filter(|l| !l.chars().all(is_js_space))
        .map(indent_of)
        .min()
        .unwrap_or(0)
}

/// `blockBody`: a body as it is detected and parsed, the indentation common to its non-blank
/// lines removed.
pub(crate) fn block_body(written: &str) -> String {
    let common = common_indent(written);
    if common == 0 {
        return written.to_string();
    }
    let mut out = String::with_capacity(written.len());
    for (i, line) in written.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&line[common.min(indent_of(line))..]);
    }
    out
}

/// `inOuterText`: `e`, raised for the body `written` found at offset `start` of `src`, placed
/// in `src`. An error without a position passes.
pub(crate) fn in_outer_text(e: Error, src: &str, start: usize, written: &str) -> Error {
    if e.line() == 0 {
        return e;
    }
    let cut = written
        .split('\n')
        .nth(e.line() - 1)
        .map_or(0, |l| common_indent(written).min(indent_of(l)));
    let lines = src[..start].matches('\n').count();
    Error::new(e.kind(), e.line() + lines, e.column() + cut, e.message())
}

/// `blockPrefix`: a block's id prefix: the host's, `-`, then the block id as an XML name part.
/// The encoding is one-to-one and never writes `-`, so no two blocks share a prefix.
pub(crate) fn block_prefix(host: &str, id: &str) -> String {
    use std::fmt::Write;
    let mut out = format!("{host}-");
    for c in id.chars() {
        match c {
            c if c.is_ascii_alphanumeric() => out.push(c),
            '_' => out.push_str("__"),
            c => {
                let _ = write!(out, "_{:x}_", u32::from(c));
            }
        }
    }
    out
}

/// The first word of a type line (`/^[^\s{[(;:]*/`): a folded block's type when no diagram is
/// detected there.
pub(crate) fn first_word(line: &str) -> &str {
    let end = line
        .find(|c| is_js_space(c) || matches!(c, '{' | '[' | '(' | ';' | ':'))
        .unwrap_or(line.len());
    &line[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{render_with, ErrorKind, RenderOptions};

    #[test]
    fn a_body_loses_its_common_indentation() {
        assert_eq!(
            block_body("    pie\n      \"a\" : 1\n\n  "),
            "pie\n  \"a\" : 1\n\n"
        );
        assert_eq!(block_body("pie\n  \"a\" : 1"), "pie\n  \"a\" : 1");
    }

    #[test]
    fn prefixes_never_collide() {
        assert_eq!(block_prefix("d", "a_b-c"), "d-a__b_2d_c");
        assert_eq!(block_prefix("d", "é"), "d-_e9_");
    }

    #[test]
    fn an_error_in_a_block_is_placed_in_the_whole_text() {
        let src = "flowchart LR\n  A --> B\n  mermaid B {\n    pie\n      \"a\" : x\n  }";
        let e = render_with(src, &RenderOptions::mermaid13()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Syntax);
        assert_eq!(e.line(), 5);
        assert!(e.column() > 6, "{e}");
    }

    /// Nested, unclosed and repeated blocks are drawn or rejected, never a panic or a hang.
    #[test]
    fn hostile_blocks_never_panic() {
        let options = RenderOptions::mermaid13();
        for head in ["flowchart LR", "stateDiagram-v2"] {
            let deep = |n: usize| {
                let mut s = String::from(head);
                for i in 0..n {
                    s.push_str(&format!("\nmermaid b{i} {{\n{head}"));
                }
                s.push_str(&"\n}".repeat(n));
                s
            };
            assert!(render_with(&deep(4), &options).is_ok());
            assert!(crate::render_text(&deep(4)).is_ok());
            assert!(render_with(&deep(5), &options).is_err());
            let sources = [
                deep(3000),
                format!("{head}\n{}", "mermaid a {\n".repeat(4000)),
                format!("{head}\n{}", "mermaid a {".repeat(4000)),
                format!("{head}\nmermaid é[\"\u{1F600}\"] {{\n\u{a0}pie\n}}"),
                format!("{head}\nmermaid a {{\r\n  info\r\n  }}\r\n"),
                format!(
                    "{head}\nmermaid a {{\n---\ntitle: [\n---\npie\n}}\na@{{ view: collapsed }}"
                ),
                format!("{head}\nmermaid a {{\n}}"),
                format!("{head}\nmermaid a {{"),
                format!("{head}\nmermaid a {{\n%%{{init: {{\n}}}}%%\ninfo\n}}"),
            ];
            for src in &sources {
                let _ = render_with(src, &options);
                let _ = crate::render_text(src);
            }
        }
    }
}
