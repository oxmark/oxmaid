//! Values every Mermaid 13 parser reads the same way: quoted strings, titles and accessible
//! names. Ports `shared/src/parser/common-values.ts`.

use crate::v13::core::svg::style::js_trim;

/// `ESCAPES` of `unquote`.
fn escape(c: char) -> char {
    match c {
        'b' => '\u{8}',
        'f' => '\u{c}',
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'v' => '\u{b}',
        '0' => '\0',
        c => c,
    }
}

/// `unquote`: the text between a string token's quotes, its backslash escapes read.
pub(crate) fn unquote(image: &str) -> String {
    let mut chars = image.chars();
    chars.next();
    chars.next_back();
    let body = chars.as_str();
    if !body.contains('\\') {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    let mut it = body.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            if let Some(e) = it.next() {
                out.push(escape(e));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `isMarkdownString`: `/^(["'])`[^`]*`\1$/`.
pub(crate) fn is_markdown_string(image: &str) -> bool {
    let b = image.as_bytes();
    b.len() >= 4
        && matches!(b[0], b'"' | b'\'')
        && b[b.len() - 1] == b[0]
        && b[1] == b'`'
        && b[b.len() - 2] == b'`'
        && !image[2..image.len() - 2].contains('`')
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// `/[\t ]{2,}/g` → `' '`.
fn squeeze_blanks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = 0usize;
    let mut first = ' ';
    for c in text.chars() {
        if is_blank(c) {
            if run == 0 {
                first = c;
            }
            run += 1;
            continue;
        }
        match run {
            0 => {}
            1 => out.push(first),
            _ => out.push(' '),
        }
        run = 0;
        out.push(c);
    }
    match run {
        0 => {}
        1 => out.push(first),
        _ => out.push(' '),
    }
    out
}

/// `oneLine`: trimmed, runs of blanks squeezed to one space.
pub(crate) fn one_line(text: &str) -> String {
    squeeze_blanks(js_trim(text))
}

/// `titleValue`: what follows `title`.
pub(crate) fn title_value(image: &str) -> String {
    let at = image.find("title").map_or(0, |i| i + 5);
    one_line(&image[at..])
}

/// `accTitleValue`: what follows `accTitle:`.
pub(crate) fn acc_title_value(image: &str) -> String {
    let from = image.find("accTitle").unwrap_or(0);
    let at = image[from..].find(':').map_or(0, |i| from + i + 1);
    one_line(&image[at..])
}

fn is_space(c: char) -> bool {
    crate::v13::core::preprocess::is_space(c)
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `accDescrValue`: the one-line form's text, or the block form's lines without their
/// leading and trailing spaces.
pub(crate) fn acc_descr_value(image: &str) -> String {
    let mut j = image.find("accDescr").map_or(0, |i| i + 8);
    while image[j..].starts_with(is_blank) {
        j += 1;
    }
    if image[j..].starts_with(':') {
        return one_line(&image[j + 1..]);
    }
    let open = image[j..].find('{').map_or(0, |i| j + i + 1);
    let close = image.rfind('}').unwrap_or(image.len()).max(open);
    let body = drop_line_ends(&drop_line_starts(&image[open..close]));
    let body = squeeze_blanks(&body);
    // `/[\n\r]{2,}/g` → `\n`.
    let mut out = String::with_capacity(body.len());
    let mut run = 0usize;
    let mut first = '\n';
    for c in body.chars().chain(std::iter::once('\u{0}')) {
        if c == '\n' || c == '\r' {
            if run == 0 {
                first = c;
            }
            run += 1;
            continue;
        }
        match run {
            0 => {}
            1 => out.push(first),
            _ => out.push('\n'),
        }
        run = 0;
        out.push(c);
    }
    out.pop();
    out
}

fn drop_line_starts(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(is_space);
        match rest.find(is_line_end) {
            None => {
                out.push_str(rest);
                return out;
            }
            Some(i) => {
                let end = i + rest[i..].chars().next().map_or(1, char::len_utf8);
                out.push_str(&rest[..end]);
                rest = &rest[end..];
            }
        }
    }
}

fn drop_line_ends(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let n = text.len();
    while i < n {
        let from = i;
        i += text[i..].find(is_space).unwrap_or(n - i);
        out.push_str(&text[from..i]);
        let a = i;
        i += text[i..].find(|c| !is_space(c)).unwrap_or(n - i);
        if i == n {
            break;
        }
        // From the last line end in the run of spaces (not its first character), if any.
        let keep = text[a..i]
            .char_indices()
            .skip(1)
            .filter(|&(_, c)| is_line_end(c))
            .last()
            .map_or(a, |(k, _)| a + k);
        out.push_str(&text[keep..i]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        assert_eq!(unquote(r#""a\"b\n""#), "a\"b\n");
        assert!(is_markdown_string("\"`a`\""));
        assert!(!is_markdown_string("\"`a\""));
        assert_eq!(
            title_value("title  Sports   in Sweden "),
            "Sports in Sweden"
        );
        assert_eq!(acc_title_value("accTitle : This  is"), "This is");
        assert_eq!(acc_descr_value("accDescr: d"), "d");
        assert_eq!(
            acc_descr_value("accDescr {\n   line one  \n\n  line two\n}"),
            "line one\nline two"
        );
    }
}
