//! Class members as v12 read them: `src/parser/member.ts`, and `parseGenericTypes` of
//! `shared/src/parser/generic-types.ts`.

use crate::v13::core::svg::style::js_trim;

/// `MemberParts`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MemberParts {
    pub(crate) method: bool,
    pub(crate) visibility: &'static str,
    pub(crate) name: String,
    pub(crate) parameters: String,
    pub(crate) return_type: String,
    pub(crate) classifier: &'static str,
}

/// `MemberLine`.
pub(crate) enum MemberLine {
    Annotation(String),
    Member(MemberParts),
    Invalid,
    Empty,
}

fn visibility_of(c: char) -> &'static str {
    match c {
        '#' => "#",
        '+' => "+",
        '~' => "~",
        '-' => "-",
        _ => "",
    }
}

fn classifier_of(c: char) -> &'static str {
    match c {
        '$' => "$",
        '*' => "*",
        _ => "",
    }
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_js_space(c: char) -> bool {
    crate::v13::core::svg::style::is_js_space(c)
}

fn collect(c: &[char]) -> String {
    c.iter().collect()
}

/// v12 kept one leading blank of a name and trimmed the rest.
fn tidy_name(name: &str) -> String {
    if name.starts_with(' ') {
        format!(" {}", js_trim(name))
    } else {
        js_trim(name).to_string()
    }
}

/// `method`: the method v12's regex read, or `None` when it finds no match.
fn method(t: &[char]) -> Option<MemberParts> {
    let n = t.len();
    let mut a = 0;
    while a <= n {
        let mut b = a;
        while b < n && !is_line_end(t[b]) {
            b += 1;
        }
        let close = if b > a {
            t[..b].iter().rposition(|&c| c == ')')
        } else {
            None
        };
        let open = match close {
            Some(c) if c > a => t[..c].iter().rposition(|&ch| ch == '('),
            _ => None,
        };
        if let (Some(close), Some(open)) = (close, open) {
            if close >= a && open > a {
                let first = t[a];
                let vis = if open >= a + 2 {
                    visibility_of(first)
                } else {
                    ""
                };
                let mut r = close + 1;
                let mut mark = "";
                if let Some(&next) = t.get(r) {
                    if is_js_space(next) || !classifier_of(next).is_empty() {
                        mark = classifier_of(next);
                        r += 1;
                    }
                }
                let mut e = r;
                while e < n && !is_line_end(t[e]) {
                    e += 1;
                }
                let rt = collect(&t[r.min(e)..e]);
                let mut return_type = js_trim(&rt).to_string();
                let mut classifier = mark;
                if classifier.is_empty() {
                    if let Some(last) = return_type.chars().last() {
                        let c = classifier_of(last);
                        if !c.is_empty() {
                            classifier = c;
                            return_type.pop();
                        }
                    }
                }
                let name_from = if vis.is_empty() { a } else { a + 1 };
                return Some(MemberParts {
                    method: true,
                    visibility: vis,
                    name: tidy_name(&collect(&t[name_from..open])),
                    parameters: js_trim(&collect(&t[open + 1..close])).to_string(),
                    return_type,
                    classifier,
                });
            }
        }
        a = b + 1;
    }
    None
}

fn attribute(text: &str) -> MemberParts {
    let visibility = text.chars().next().map_or("", visibility_of);
    let classifier = text.chars().last().map_or("", classifier_of);
    let mut name = text;
    if !visibility.is_empty() {
        name = &name[1..];
    }
    if !classifier.is_empty() && !name.is_empty() {
        name = &name[..name.len() - 1];
    }
    MemberParts {
        method: false,
        visibility,
        name: tidy_name(name),
        parameters: String::new(),
        return_type: String::new(),
        classifier,
    }
}

/// `readMember`: one member line, trimmed as v12 did.
pub(crate) fn read_member(line: &str) -> MemberLine {
    let text = js_trim(line);
    if text.len() >= 4 && text.starts_with("<<") && text.ends_with(">>") {
        return MemberLine::Annotation(text[2..text.len() - 2].to_string());
    }
    if text.find(')').is_some_and(|i| i > 0) {
        let chars: Vec<char> = text.chars().collect();
        return method(&chars).map_or(MemberLine::Invalid, MemberLine::Member);
    }
    if text.is_empty() {
        MemberLine::Empty
    } else {
        MemberLine::Member(attribute(text))
    }
}

/// v12 `processSet`: the `~`s paired from both ends inwards become `open` … `close`.
fn process_set(input: &str, open: &str, close: &str, out: &mut String) {
    let count = input.matches('~').count();
    if count <= 1 {
        out.push_str(input);
        return;
    }
    let mut text = input;
    if count % 2 != 0 && text.starts_with('~') {
        text = &text[1..];
        out.push('~');
    }
    let at: Vec<usize> = text.match_indices('~').map(|(i, _)| i).collect();
    let mut repl: Vec<(usize, &str)> = Vec::new();
    let mut k = 0;
    while at.len() > k && k < at.len() - 1 - k {
        repl.push((at[k], open));
        repl.push((at[at.len() - 1 - k], close));
        k += 1;
    }
    repl.sort_unstable_by_key(|r| r.0);
    let mut from = 0;
    for (i, s) in repl {
        out.push_str(&text[from..i]);
        out.push_str(s);
        from = i + 1;
    }
    out.push_str(&text[from..]);
}

/// `parseGenericTypes(input, [open, close])`.
pub(crate) fn parse_generic_types(input: &str, open: &str, close: &str) -> String {
    if !input.contains('~') {
        return input.to_string();
    }
    let mut sets: Vec<&str> = Vec::new();
    for (i, part) in input.split(',').enumerate() {
        if i > 0 {
            sets.push(",");
        }
        sets.push(part);
    }
    let mut out = String::with_capacity(input.len() + 8);
    let mut pieces: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sets.len() {
        let joins = sets[i] == "," && i > 0 && i + 1 < sets.len();
        let mut s = String::new();
        if joins && sets[i - 1].matches('~').count() == 1 && sets[i + 1].matches('~').count() == 1 {
            pieces.pop();
            let joined = format!("{},{}", sets[i - 1], sets[i + 1]);
            process_set(&joined, open, close, &mut s);
            i += 1;
        } else {
            process_set(sets[i], open, close, &mut s);
        }
        pieces.push(s);
        i += 1;
    }
    for p in pieces {
        out.push_str(&p);
    }
    out
}

/// `shown`: a member's text with each generic's `~ … ~` as the brackets.
fn shown(m: &MemberParts, open: &str, close: &str) -> String {
    let mut text = String::from(m.visibility);
    text.push_str(&parse_generic_types(&m.name, open, close));
    if m.method {
        text.push('(');
        text.push_str(&parse_generic_types(js_trim(&m.parameters), open, close));
        text.push(')');
        if !m.return_type.is_empty() {
            text.push_str(" : ");
            text.push_str(&parse_generic_types(&m.return_type, open, close));
        }
    }
    js_trim(&text).to_string()
}

/// `memberLabel`: a member row's text as the label layout reads it.
pub(crate) fn member_label(m: &MemberParts) -> String {
    shown(m, "&lt;", "&gt;")
}
