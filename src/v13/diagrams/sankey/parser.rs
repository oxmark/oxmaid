//! The sankey parser. Ports `src/parser/{lexer,parser,values,names,ids}.ts` of
//! `@mermaid-js/diagram-sankey`: the text v12's jison lexer read (comments and directives cut,
//! line breaks as LF, the ends trimmed, runs of line breaks as one), then
//! `SANKEY NEWLINE record (NEWLINE record)*`. Every error diagnostic is a rejected source; a
//! cycle is one (D393).

use std::collections::HashMap;

use super::d3::has_cycle;
use super::{SankeyLink, SankeyModel, SankeyNode};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{is_space, Preprocessed};
use crate::v13::shared::parser::rule::escape_id;
use crate::Result;

/// The v12 text: its characters and the source offset of each.
struct V12Text {
    text: Vec<u8>,
    at: Vec<usize>,
}

/// `commentAt`: the offset of the comment text when the line from `ls` is a `%%` comment.
fn comment_at(
    src: &[u8],
    ls: usize,
    directive_at: &dyn Fn(usize) -> Option<usize>,
) -> Option<usize> {
    let past = |mut i: usize| {
        while let Some(e) = directive_at(i) {
            i = e;
        }
        i
    };
    let mut q = past(ls);
    while q < src.len() && (src[q] as char).is_ascii_whitespace() {
        q = past(q + 1);
    }
    if src.get(q) != Some(&b'%') {
        return None;
    }
    let second = past(q + 1);
    if src.get(second) != Some(&b'%') {
        return None;
    }
    let third = past(second + 1);
    (third < src.len() && !matches!(src[third], b'{' | b'\n' | b'\r')).then_some(third)
}

/// The view of the body without its directives and comment lines, then v12's rewrites.
fn v12_text(src: &str, pre: &Preprocessed) -> V12Text {
    let b = src.as_bytes();
    let from = pre.body_start;
    let dirs: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (d.range.start, d.range.end))
        .filter(|&(_, e)| e > from)
        .collect();
    let directive_at = |i: usize| dirs.iter().find(|d| d.0 == i).map(|d| d.1);
    let mut holes: Vec<(usize, usize)> = dirs.clone();
    if src[from..].contains("%%") {
        let mut ls = from;
        while ls < b.len() {
            if let Some(third) = comment_at(b, ls, &directive_at) {
                let mut e = third;
                while e < b.len() && b[e] != b'\n' && b[e] != b'\r' {
                    e += 1;
                }
                if b.get(e) == Some(&b'\r') {
                    e += 1;
                }
                if b.get(e) == Some(&b'\n') {
                    e += 1;
                }
                holes.push((ls, e));
                ls = e.max(ls + 1);
                continue;
            }
            let mut e = ls;
            while e < b.len() && b[e] != b'\n' && b[e] != b'\r' {
                e += 1;
            }
            if e >= b.len() {
                break;
            }
            ls = if b[e] == b'\r' && b.get(e + 1) == Some(&b'\n') {
                e + 2
            } else {
                e + 1
            };
        }
    }
    holes.sort_unstable();
    let mut text = Vec::with_capacity(b.len() - from);
    let mut at = Vec::with_capacity(b.len() - from);
    let mut h = 0;
    let mut q = from;
    while q < b.len() {
        while h < holes.len() && holes[h].1 <= q {
            h += 1;
        }
        if h < holes.len() && holes[h].0 <= q {
            q = holes[h].1;
            continue;
        }
        let c = b[q];
        if c == b'\r' {
            text.push(b'\n');
            at.push(q);
            q += if b.get(q + 1) == Some(&b'\n') { 2 } else { 1 };
            continue;
        }
        if c == b'#' {
            let mut j = q + 1;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            if j > q + 1 && b.get(j) == Some(&b';') {
                // An entity placeholder: a character no rule reads.
                text.push(0);
                at.push(q);
                q = j + 1;
                continue;
            }
        }
        text.push(c);
        at.push(q);
        q += 1;
    }
    // `prepareTextForParsing`: trim, and collapse runs of line breaks.
    let space = |c: u8| c < 0x80 && is_space(c as char);
    let mut lo = 0;
    let mut hi = text.len();
    while lo < hi && space(text[lo]) {
        lo += 1;
    }
    while hi > lo && space(text[hi - 1]) {
        hi -= 1;
    }
    let mut out = V12Text {
        text: Vec::with_capacity(hi - lo),
        at: Vec::with_capacity(hi - lo),
    };
    for i in lo..hi {
        if i > lo && text[i] == b'\n' && text[i - 1] == b'\n' {
            continue;
        }
        out.text.push(text[i]);
        out.at.push(at[i]);
    }
    out
}

/// `{TEXTDATA}`: printable ASCII but `"` and `,`.
fn is_text_data(c: u8) -> bool {
    (0x20..=0x7e).contains(&c) && c != b'"' && c != b','
}

/// `numberEnd`.
fn number_end(s: &str) -> usize {
    let b = s.as_bytes();
    let digits = |i: usize| {
        let mut j = i;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        j
    };
    let from = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    if s[from..].starts_with("Infinity") {
        return from + 8;
    }
    let mut i = digits(from);
    let mut count = i - from;
    if b.get(i) == Some(&b'.') {
        let j = digits(i + 1);
        count += j - i - 1;
        if count > 0 {
            i = j;
        }
    }
    if count == 0 {
        return 0;
    }
    if !matches!(b.get(i), Some(b'e' | b'E')) {
        return i;
    }
    let at = if matches!(b.get(i + 1), Some(b'+' | b'-')) {
        i + 2
    } else {
        i + 1
    };
    let end = digits(at);
    if end > at {
        end
    } else {
        i
    }
}

/// `parseFloat` of a trimmed text.
fn parse_float(s: &str) -> f64 {
    let end = number_end(s);
    if end == 0 {
        return f64::NAN;
    }
    let head = &s[..end];
    let (sign, body) = match head.as_bytes()[0] {
        b'-' => (-1.0, &head[1..]),
        b'+' => (1.0, &head[1..]),
        _ => (1.0, head),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    sign * body.parse::<f64>().unwrap_or(f64::NAN)
}

/// One field: its text and whether it was quoted.
struct Field {
    text: String,
    quoted: bool,
}

/// `parseSankey`.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<SankeyModel> {
    let v = v12_text(src, pre);
    let t = &v.text;
    let n = t.len();
    let fail = |p: usize, msg: &str| {
        let at = v.at.get(p).copied().unwrap_or(src.len());
        syntax_error(src, at, msg.to_string())
    };
    // The header, in INITIAL: `sankey-beta` or `sankey`, case-insensitive, then `\b`.
    let keyword = |word: &str, q: usize| {
        let w = word.as_bytes();
        q + w.len() <= n
            && t[q..q + w.len()].eq_ignore_ascii_case(w)
            && !t
                .get(q + w.len())
                .is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_')
    };
    let mut p = if keyword("sankey-beta", 0) {
        11
    } else if keyword("sankey", 0) {
        6
    } else {
        return Err(fail(0, "A sankey diagram starts with `sankey`"));
    };
    if t.get(p) != Some(&b'\n') {
        return Err(fail(p, "Expected a line break after `sankey`"));
    }
    p += 1;

    let field = |p: &mut usize| -> Result<Field> {
        match t.get(*p) {
            Some(b'"') => {
                let open = *p;
                let mut j = *p + 1;
                let mut text = String::new();
                loop {
                    match t.get(j) {
                        Some(b'"') if t.get(j + 1) == Some(&b'"') => {
                            text.push_str("\"\"");
                            j += 2;
                        }
                        Some(b'"') => break,
                        Some(&c) if is_text_data(c) || c == b',' || c == b'\n' => {
                            text.push(c as char);
                            j += 1;
                        }
                        _ => return Err(fail(open, "Unclosed or invalid quoted field")),
                    }
                }
                if text.is_empty() {
                    return Err(fail(open, "A quoted field may not be empty"));
                }
                *p = j + 1;
                Ok(Field { text, quoted: true })
            }
            Some(&c) if is_text_data(c) => {
                let s = *p;
                while *p < n && is_text_data(t[*p]) {
                    *p += 1;
                }
                Ok(Field {
                    text: String::from_utf8_lossy(&t[s..*p]).into_owned(),
                    quoted: false,
                })
            }
            _ => Err(fail(*p, "Expected a field")),
        }
    };
    let comma = |p: &mut usize| -> Result<()> {
        if t.get(*p) == Some(&b',') {
            *p += 1;
            Ok(())
        } else {
            Err(fail(*p, "Expected a comma"))
        }
    };
    let name_of = |f: &Field| {
        let trimmed = crate::v13::core::svg::style::js_trim(&f.text);
        if trimmed.contains("\"\"") {
            trimmed.replace("\"\"", "\"")
        } else {
            trimmed.to_string()
        }
    };

    let mut nodes: Vec<SankeyNode> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    let mut links: Vec<SankeyLink> = Vec::new();
    let mut seen: HashMap<(usize, usize), u32> = HashMap::new();
    loop {
        let source = field(&mut p)?;
        comma(&mut p)?;
        let target = field(&mut p)?;
        comma(&mut p)?;
        let value = field(&mut p)?;
        match t.get(p) {
            None => {}
            Some(b'\n') => p += 1,
            Some(_) => return Err(fail(p, "Expected a line break")),
        }
        let mut node = |f: &Field| -> Result<(usize, String)> {
            let name = name_of(f);
            if let Some(&i) = by_name.get(&name) {
                return Ok((i, name));
            }
            let i = nodes.len();
            let markdown = f.quoted && {
                let b = name.as_bytes();
                b.len() >= 2
                    && b[0] == b'`'
                    && b[b.len() - 1] == b'`'
                    && !name[1..name.len() - 1].contains('`')
            };
            nodes.push(SankeyNode {
                ast: format!("node:{}", escape_id(&name)),
                id: name.clone(),
                markdown,
            });
            by_name.insert(name.clone(), i);
            if nodes.len() > limits.max_nodes {
                return Err(limit_error(format!(
                    "The diagram has more than {} nodes.",
                    limits.max_nodes
                )));
            }
            Ok((i, name))
        };
        let (from, sname) = node(&source)?;
        let (to, tname) = node(&target)?;
        let number = parse_float(crate::v13::core::svg::style::js_trim(&value.text));
        let count = seen.entry((from, to)).or_insert(0);
        *count += 1;
        let id = format!("link:{}->{}", escape_id(&sname), escape_id(&tname));
        let ast = if *count == 1 {
            id
        } else {
            format!("{id}@{count}")
        };
        links.push(SankeyLink {
            source: from,
            target: to,
            flow: if number >= 0.0 && number != f64::INFINITY {
                number
            } else {
                0.0
            },
            ast,
        });
        if links.len() > limits.max_edges {
            return Err(limit_error(format!(
                "The diagram has more than {} links.",
                limits.max_edges
            )));
        }
        if p >= n {
            break;
        }
    }
    let pairs: Vec<(usize, usize)> = links.iter().map(|l| (l.source, l.target)).collect();
    if has_cycle(nodes.len(), &pairs) {
        return Err(syntax_error(
            src,
            pre.body_start,
            "Sankey diagrams cannot have circular links",
        ));
    }
    Ok(SankeyModel {
        nodes,
        links,
        title: pre.front_matter.as_ref().and_then(|f| f.title.clone()),
    })
}
