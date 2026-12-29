//! Source splitting shared by all diagram types.

/// A meaningful source line (not blank, not a comment, not front matter).
pub(crate) struct Line<'a> {
    /// Line number, starting at 1.
    pub number: usize,
    /// Text without leading whitespace. Trailing whitespace is kept: Mermaid
    /// gives `subgraph one ` (with a trailing space) a generated id.
    pub text: &'a str,
    /// Column (in chars, from 0) where `text` starts.
    pub offset: usize,
}

/// A source split into its parts.
pub(crate) struct Source<'a> {
    /// YAML front matter between the leading `---` lines, if any.
    pub front_matter: Option<String>,
    /// Bodies of `%%{ ... }%%` directives.
    pub directives: Vec<&'a str>,
    /// Meaningful lines.
    pub lines: Vec<Line<'a>>,
}

/// Splits the source: YAML front matter, `%%{...}%%` directives, and the
/// meaningful lines (`%%` comments and blank lines are dropped).
pub(crate) fn split(src: &str) -> Source<'_> {
    let mut out = Source {
        front_matter: None,
        directives: Vec::new(),
        lines: Vec::new(),
    };
    scan(src, Some(&mut out));
    out
}

/// Stops after the first meaningful line without collecting the body.
pub(crate) fn first_line(src: &str) -> Option<Line<'_>> {
    scan(src, None)
}

fn scan<'a>(src: &'a str, mut out: Option<&mut Source<'a>>) -> Option<Line<'a>> {
    let mut seen_content = false;
    let mut front: Option<Vec<&str>> = None;
    let mut offset = 0;
    let mut directive_end = 0;
    for (i, line) in src.split_inclusive('\n').enumerate() {
        let line_start = offset;
        offset += line.len();
        if directive_end >= offset {
            continue;
        }
        let line_end = line_start
            + line
                .strip_suffix('\n')
                .map_or(line, |line| line.strip_suffix('\r').unwrap_or(line))
                .len();
        let mut start = line_start.max(directive_end);
        let mut raw = src.get(start..line_end).unwrap_or_default();
        let text = raw.trim_start();
        if let Some(fm) = front.as_mut() {
            if text.trim_end() == "---" {
                if let Some(out) = out.as_deref_mut() {
                    let mut text = fm.join("\n");
                    if !fm.is_empty() {
                        text.push('\n');
                    }
                    out.front_matter = Some(text);
                }
                front = None;
            } else if out.is_some() {
                fm.push(raw);
            }
            continue;
        }
        if text.is_empty() {
            continue;
        }
        if !seen_content && text.trim_end() == "---" {
            seen_content = true;
            front = Some(Vec::new());
            continue;
        }
        seen_content = true;
        let mut text = text;
        while text.starts_with("%%{") {
            let body_start = start + raw.len() - text.len() + 3;
            let rest = &src[body_start..];
            if !starts_directive(rest.chars()) {
                break;
            }
            let Some(end) = directive_length(rest.chars()) else {
                // A started directive without a terminator owns the rest of the source.
                directive_end = src.len();
                text = "";
                break;
            };
            let len = rest.char_indices().nth(end).map_or(rest.len(), |(i, _)| i);
            if let Some(out) = out.as_deref_mut() {
                out.directives.push(&rest[..len - 3]);
            }
            directive_end = body_start + len;
            start = directive_end;
            raw = src.get(start..line_end).unwrap_or_default();
            text = raw.trim_start();
        }
        if text.is_empty() || text.starts_with("%%") {
            continue;
        }
        let lead = raw.len() - text.len();
        let line = Line {
            number: i + 1,
            text,
            offset: src[line_start..start + lead].chars().count(),
        };
        match out.as_deref_mut() {
            Some(out) => out.lines.push(line),
            None => return Some(line),
        }
    }
    None
}

/// Source text prepared the way Mermaid hands it to a Jison parser: CRLF
/// normalized, front matter and `%%{...}%%` directives removed, whole-line
/// `%%` comments dropped, leading whitespace trimmed, `#name;` entities
/// encoded, and a final newline added. Each char keeps its position in the
/// original source for error reporting.
pub(crate) struct Prepared {
    pub text: Vec<char>,
    /// Original char index of each char of `text` (one past the end for the
    /// added newline).
    pub origin: Vec<usize>,
    /// Line starts (char indexes) of the original source.
    line_starts: Vec<usize>,
}

/// Marks the start of a named entity (`ﬂ°name¶ß` in Mermaid).
pub(crate) const ENTITY_OPEN: &str = "\u{FB02}\u{B0}";
/// Marks the start of a numeric entity.
pub(crate) const ENTITY_NUM_OPEN: &str = "\u{FB02}\u{B0}\u{B0}";
/// Marks the end of an entity.
pub(crate) const ENTITY_CLOSE: &str = "\u{B6}\u{DF}";

/// Decodes sequence entity markers to text before it is escaped for SVG.
pub(crate) fn decode_entity_markers(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains(ENTITY_OPEN) {
        return s.into();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some((before, after)) = rest.split_once(ENTITY_OPEN) {
        out.push_str(before);
        let (numeric, name_and_tail) = after
            .strip_prefix('°')
            .map_or((false, after), |tail| (true, tail));
        let name_end = name_and_tail
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let (name, tail) = name_and_tail.split_at(name_end);
        let Some(tail) = tail.strip_prefix(ENTITY_CLOSE).filter(|_| !name.is_empty()) else {
            out.push_str(ENTITY_OPEN);
            rest = after;
            continue;
        };
        append_entity(&mut out, name, numeric);
        rest = tail;
    }
    out.push_str(rest);
    out.into()
}

/// Returns the entity name immediately after a source `#`, including a required terminator.
pub(crate) fn source_entity_name(text: &str) -> Option<&str> {
    let len = text
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        .count();
    (len > 0 && text.as_bytes().get(len) == Some(&b';')).then(|| &text[..len])
}

/// Decodes Mermaid entity syntax without preparing or rewriting source statements.
pub(crate) fn decode_source_entities(text: &str) -> std::borrow::Cow<'_, str> {
    let mut decoded = String::new();
    let mut start = 0;
    for (index, _) in text.match_indices('#') {
        if let Some(name) = source_entity_name(&text[index + 1..]) {
            decoded.push_str(&text[start..index]);
            append_entity(&mut decoded, name, name.bytes().all(|b| b.is_ascii_digit()));
            start = index + name.len() + 2;
        }
    }
    if start == 0 {
        return text.into();
    }
    decoded.push_str(&text[start..]);
    decoded.into()
}

fn append_entity(out: &mut String, name: &str, numeric: bool) {
    if numeric {
        out.push(
            name.parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .filter(|&c| crate::svg::is_xml_char(c))
                .unwrap_or('�'),
        );
    } else if let Some(c) = named_entity(name) {
        out.push(c);
    } else {
        out.push('&');
        out.push_str(name);
        out.push(';');
    }
}

pub(crate) fn named_entity(name: &str) -> Option<char> {
    Some(match name {
        "quot" => '"',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "apos" => '\'',
        "colon" => ':',
        "Tab" => '\t',
        "NewLine" => '\n',
        "sol" => '/',
        "bsol" => '\\',
        "num" => '#',
        "percnt" => '%',
        "semi" => ';',
        "commat" => '@',
        "equals" => '=',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "laquo" => '«',
        "raquo" => '»',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "deg" => '°',
        "euro" => '€',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        "harr" => '↔',
        "times" => '×',
        "divide" => '÷',
        "plusmn" => '±',
        "middot" => '·',
        "bull" => '•',
        "sect" => '§',
        "para" => '¶',
        _ => return None,
    })
}

impl Prepared {
    pub fn new(src: &str) -> Self {
        Self::cleaned(src, false)
    }

    /// [`Prepared::new`] of a source whose front matter is already cut off: a `---` block at
    /// its start is text.
    pub fn of_body(src: &str) -> Self {
        Self::cleaned(src, true)
    }

    fn cleaned(src: &str, body: bool) -> Self {
        let lead = src.trim_start_matches(is_js_space);
        if !lead.starts_with("---") && !src.bytes().any(|b| matches!(b, b'\r' | b'%' | b'#' | b'"'))
        {
            // In the absence of cleanup syntax, keep the original char indexes
            // while writing directly to the lexer's buffers.
            let mut text = Vec::with_capacity(lead.len() + 1);
            let mut origin = Vec::with_capacity(lead.len() + 1);
            let mut line_starts = vec![0];
            let mut pos = 0;
            for c in src[..src.len() - lead.len()].chars() {
                pos += 1;
                if c == '\n' {
                    line_starts.push(pos);
                }
            }
            for c in lead.chars() {
                text.push(c);
                origin.push(pos);
                pos += 1;
                if c == '\n' {
                    line_starts.push(pos);
                }
            }
            text.push('\n');
            origin.push(pos);
            return Prepared {
                text,
                origin,
                line_starts,
            };
        }

        let raw: Vec<char> = src.chars().collect();
        let mut line_starts = vec![0];
        for (i, c) in raw.iter().enumerate() {
            if *c == '\n' {
                line_starts.push(i + 1);
            }
        }
        // CRLF / CR to LF.
        let mut cs: Vec<(char, usize)> = Vec::with_capacity(raw.len() + 1);
        let mut i = 0;
        while i < raw.len() {
            if raw[i] == '\r' {
                cs.push(('\n', i));
                if raw.get(i + 1) == Some(&'\n') {
                    i += 1;
                }
            } else {
                cs.push((raw[i], i));
            }
            i += 1;
        }
        let cs = requote_attributes(cs);
        let cs = if body { cs } else { strip_front_matter(cs) };
        let cs = remove_directives(cs);
        let cs = cleanup_comments(cs);
        let mut cs = encode_entities(cs);
        cs.push(('\n', raw.len()));
        let (text, origin) = cs.into_iter().unzip();
        Prepared {
            text,
            origin,
            line_starts,
        }
    }

    /// Line and column (both from 1) in the original source of `text[i]`.
    pub fn line_col(&self, i: usize) -> (usize, usize) {
        let o = self
            .origin
            .get(i)
            .copied()
            .unwrap_or_else(|| self.origin.last().copied().unwrap_or(0));
        let line = self.line_starts.partition_point(|&s| s <= o);
        (line, o - self.line_starts[line - 1] + 1)
    }
}

type Chars = Vec<(char, usize)>;

/// `<tag a="x">` becomes `<tag a='x'>`, as Mermaid's `cleanupText` does.
fn requote_attributes(cs: Chars) -> Chars {
    let mut out = cs;
    let mut i = 0;
    while i < out.len() {
        if out[i].0 == '<'
            && out
                .get(i + 1)
                .is_some_and(|(c, _)| c.is_ascii_alphanumeric() || *c == '_')
        {
            if let Some(end) = out[i..].iter().position(|(c, _)| *c == '>') {
                let end = i + end;
                // Inside the tag, `="..."` becomes `='...'`.
                let mut j = i + 1;
                while j + 1 < end {
                    if out[j].0 == '=' && out[j + 1].0 == '"' {
                        if let Some(close) = out[j + 2..end].iter().position(|(c, _)| *c == '"') {
                            out[j + 1].0 = '\'';
                            out[j + 2 + close].0 = '\'';
                            j = j + 3 + close;
                            continue;
                        }
                    }
                    j += 1;
                }
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// Removes a leading `---` ... `---` YAML block.
fn strip_front_matter(mut cs: Chars) -> Chars {
    let indent_len = cs
        .iter()
        .take_while(|&&(c, _)| is_js_space(c) && c != '\n' && c != '\r')
        .count();
    let (indent, rest) = cs.split_at(indent_len);
    let fence = |r: &[(char, usize)]| r.iter().take(3).map(|c| c.0).eq(['-', '-', '-']);
    if !fence(rest) {
        return cs;
    }
    // Opening line: `---` then whitespace up to a newline.
    let mut i = 3;
    let mut open_end = None;
    while i < rest.len() && is_js_space(rest[i].0) {
        if rest[i].0 == '\n' {
            open_end = Some(i);
            break;
        }
        i += 1;
    }
    let Some(open_end) = open_end else {
        return cs;
    };
    // Closing line: newline, indent, `---`, whitespace, then newlines.
    let mut j = open_end;
    while j < rest.len() {
        let tail = &rest[j + 1..];
        if rest[j].0 == '\n'
            && tail.len() >= indent_len
            && fence(&tail[indent_len..])
            && tail.iter().zip(indent).all(|(a, b)| a.0 == b.0)
        {
            let mut k = j + 1 + indent_len + 3;
            while k < rest.len() && is_js_space(rest[k].0) && rest[k].0 != '\n' {
                k += 1;
            }
            if k < rest.len() && rest[k].0 == '\n' {
                while k < rest.len() && is_js_space(rest[k].0) {
                    k += 1;
                }
                // Back up to just after the last newline of the run.
                let mut end = k;
                while end > 0 && rest[end - 1].0 != '\n' {
                    end -= 1;
                }
                cs.drain(..indent_len + end);
                return cs;
            }
        }
        j += 1;
    }
    cs
}

fn starts_directive(mut body: impl Iterator<Item = char>) -> bool {
    body.find(|&c| !is_js_space(c))
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Number of characters through the first directive terminator outside a string.
fn directive_length(body: impl Iterator<Item = char>) -> Option<usize> {
    let mut chars = body.enumerate();
    let mut quote = None;
    let mut previous = ['\0'; 2];
    while let Some((i, c)) = chars.next() {
        if let Some(open) = quote {
            match c {
                '\\' => {
                    chars.next();
                }
                c if c == open => quote = None,
                _ => {}
            }
            continue;
        }
        if matches!(c, '"' | '\'') {
            quote = Some(c);
            previous = ['\0'; 2];
        } else if previous == ['}', '%'] && c == '%' {
            return Some(i + 1);
        } else {
            previous = [previous[1], c];
        }
    }
    None
}

/// Removes `%%{ ... }%%` directives.
fn remove_directives(cs: Chars) -> Chars {
    let mut out = Vec::with_capacity(cs.len());
    let mut i = 0;
    while i < cs.len() {
        if cs[i..].iter().take(3).map(|&(c, _)| c).eq(['%', '%', '{']) {
            let body = cs[i + 3..].iter().map(|&(c, _)| c);
            if starts_directive(body.clone()) {
                i = directive_length(body).map_or(cs.len(), |length| i + 3 + length);
                continue;
            }
        }
        out.push(cs[i]);
        i += 1;
    }
    out
}

/// Mermaid's `cleanupComments`: `^\s*%%(?!{)[^\n]+\n?` lines removed, then
/// leading whitespace trimmed.
fn cleanup_comments(cs: Chars) -> Chars {
    let mut out: Chars = Vec::with_capacity(cs.len());
    let mut i = 0;
    let mut at_line_start = true;
    while i < cs.len() {
        if at_line_start {
            let mut j = i;
            while j < cs.len() && is_js_space(cs[j].0) {
                j += 1;
            }
            // `\s*` may cross lines: the match starts here and ends after the
            // `%%` line.
            if j + 2 < cs.len()
                && cs[j].0 == '%'
                && cs.get(j + 1).map(|c| c.0) == Some('%')
                && cs.get(j + 2).is_some_and(|c| c.0 != '{' && c.0 != '\n')
            {
                let mut k = j + 2;
                while k < cs.len() && cs[k].0 != '\n' {
                    k += 1;
                }
                if k < cs.len() {
                    k += 1;
                }
                i = k;
                at_line_start = true;
                continue;
            }
        }
        at_line_start = cs[i].0 == '\n';
        out.push(cs[i]);
        i += 1;
    }
    let lead = out.iter().take_while(|c| is_js_space(c.0)).count();
    out.drain(..lead);
    out
}

/// Mermaid's `encodeEntities`.
fn encode_entities(cs: Chars) -> Chars {
    if !cs.iter().any(|&(c, _)| c == '#') {
        return cs;
    }
    let mut cs = drop_style_semicolon(cs, "style");
    cs = drop_style_semicolon(cs, "classDef");
    let mut out: Chars = Vec::with_capacity(cs.len());
    let mut i = 0;
    while i < cs.len() {
        if cs[i].0 == '#' {
            let len = cs[i + 1..]
                .iter()
                .take_while(|(c, _)| c.is_ascii_alphanumeric() || *c == '_')
                .count();
            if len > 0 && cs.get(i + 1 + len).is_some_and(|(c, _)| *c == ';') {
                let numeric = cs[i + 1..i + 1 + len].iter().all(|c| c.0.is_ascii_digit());
                let open = if numeric {
                    ENTITY_NUM_OPEN
                } else {
                    ENTITY_OPEN
                };
                out.extend(open.chars().map(|c| (c, cs[i].1)));
                out.extend_from_slice(&cs[i + 1..i + 1 + len]);
                out.extend(ENTITY_CLOSE.chars().map(|c| (c, cs[i + 1 + len].1)));
                i += len + 2;
                continue;
            }
        }
        out.push(cs[i]);
        i += 1;
    }
    out
}

/// `/keyword.*:\S*#.*;/g` matches lose their last char (the line's last `;`).
fn drop_style_semicolon(mut cs: Chars, keyword: &str) -> Chars {
    let kw: Vec<char> = keyword.chars().collect();
    let mut line_start = 0;
    while line_start < cs.len() {
        let line_end = cs[line_start..]
            .iter()
            .position(|c| matches!(c.0, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
            .map_or(cs.len(), |p| line_start + p);
        let line: Vec<char> = cs[line_start..line_end].iter().map(|c| c.0).collect();
        let mut remove = None;
        if let Some(s) = (0..line.len()).find(|&s| line[s..].starts_with(&kw)) {
            // A `:` after the keyword, then non-space chars up to a `#`,
            // then a `;` somewhere after.
            let last_semi = line.iter().rposition(|&c| c == ';');
            let ok = (s + kw.len()..line.len()).any(|c| {
                line[c] == ':'
                    && line[c + 1..]
                        .iter()
                        .take_while(|&&ch| !is_js_space(ch))
                        .enumerate()
                        .any(|(k, &ch)| ch == '#' && last_semi.is_some_and(|ls| ls > c + 1 + k))
            });
            if ok {
                remove = last_semi.map(|p| line_start + p);
            }
        }
        if let Some(r) = remove {
            cs.remove(r);
            line_start = line_end; // the line shrank by one; `line_end - 1` + 1
            continue;
        }
        line_start = line_end + 1;
    }
    cs
}
