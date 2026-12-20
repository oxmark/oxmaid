//! The label handler (D797): `packages/core/src/text/label-source.ts` and `readLabel` of
//! `markdown-warning.ts` (whose warnings are not emitted).

use super::label::Markup;

/// A label as `layout_label` takes it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LabelSource {
    /// The label, each written `\n` already a `<br>`, except in math.
    pub text: String,
    pub markup: Markup,
}

/// `withoutEndBreaks`: `text` without the blanks and `<br>`s at its end.
pub(crate) fn without_end_breaks(text: &str) -> &str {
    let mut end = text.len();
    loop {
        while end > 0 && text.as_bytes()[end - 1] <= b' ' {
            end -= 1;
        }
        let Some(open) = text[..end].rfind('<') else {
            return &text[..end];
        };
        if !is_br(&text[open..end]) {
            return &text[..end];
        }
        end = open;
    }
}

/// `^<br\s*\/?>$`, case-insensitive.
fn is_br(t: &str) -> bool {
    let Some(rest) = t
        .get(..3)
        .filter(|h| h.eq_ignore_ascii_case("<br"))
        .map(|_| &t[3..])
    else {
        return false;
    };
    let rest = rest.trim_start_matches(crate::v13::core::svg::style::is_js_space);
    rest == ">" || rest == "/>"
}

/// `RE_WRITTEN_BREAK` replaced: each written `\n` (or `\N`) becomes `<br>`, `$$…$$` kept.
fn written_breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0;
    let b = text.as_bytes();
    while i < b.len() {
        if b[i] == b'$' && b.get(i + 1) == Some(&b'$') {
            if let Some(close) = text[i + 2..].find("$$") {
                let end = i + 2 + close + 2;
                out.push_str(&text[i..end]);
                i = end;
                continue;
            }
        }
        if b[i] == b'\\' && matches!(b.get(i + 1), Some(b'n' | b'N')) {
            out.push_str("<br>");
            i += 2;
            continue;
        }
        let c = text[i..].chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// `/\n\s*\n/g` replaced by `\n`.
fn blank_lines(text: &str) -> String {
    use crate::v13::core::svg::style::is_js_space;
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(p) = rest.find('\n') {
        out.push_str(&rest[..p]);
        let after = &rest[p + 1..];
        // The greedy `\s*` backtracks to the last `\n` of the white space run.
        let run_end = after.find(|c: char| !is_js_space(c)).unwrap_or(after.len());
        if let Some(last) = after[..run_end].rfind('\n') {
            out.push('\n');
            rest = &after[last + 1..];
        } else {
            out.push('\n');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// `labelSource`: reads a label as written. `markdown` is set when a parser already found a
/// quoted markdown string; `always` is the config's `markdownAlwaysOn`.
pub(crate) fn label_source(label: &str, markdown: bool, always: bool) -> LabelSource {
    let last_end = label
        .chars()
        .last()
        .is_some_and(|c| (c as u32) <= 0x20 || c == '>');
    let read = label.contains(['`', '\\', '\n']) || last_end;
    let quoted = if markdown || !read {
        None
    } else {
        let t = crate::v13::core::svg::style::js_trim(label);
        t.strip_prefix("\"`")
            .and_then(|r| r.strip_suffix("`\""))
            .filter(|inner| !inner.contains('`'))
    };
    let text = if read {
        without_end_breaks(&blank_lines(&written_breaks(quoted.unwrap_or(label)))).to_string()
    } else {
        label.to_string()
    };
    LabelSource {
        text,
        markup: if markdown || quoted.is_some() || always {
            Markup::Markdown
        } else {
            Markup::Plain
        },
    }
}
