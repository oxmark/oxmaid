//! The v12 source view the chart lexers read (a copy of `diagrams/sequence/view.rs` of the
//! sequence port, to merge into `shared` once both land): `packages/core/src/parser-kit/source-view.ts`
//! (`sourceView`, `cook`) and the text preparation of `packages/shared/src/parser/state-lexer.ts`
//! (`lexerText`, `entityPlaceholders`, `crlf: 'keep'`), as the state lexers use them.
//!
//! The view is the source with v12's removed spans cut out (line comments, directives and the
//! `;` that `encodeEntities` dropped). Token offsets are byte offsets into it; the lexer reads
//! [`View::text`] (CRs as LFs, each `#name;` entity masked, one line break appended), and
//! [`View::cook`] rebuilds the text v12's parser saw for a token from [`View::raw`].

use crate::v13::core::preprocess::is_space;
use crate::v13::core::text::entities::entity_at;

/// The source view of one diagram body.
pub(crate) struct View {
    /// The source with the removed spans cut out, CRs as written.
    pub raw: String,
    /// What the lexer reads: `raw` with CRs as LFs, the `#` and `;` of each `#name;` entity as
    /// `\x01` and `\x02` (no rule takes them), and the `\n` v12 appended.
    pub text: Vec<u8>,
    /// `raw` offsets whose `"` v12 turned into `'` (a tag attribute's quotes); empty when none.
    quoted: Vec<bool>,
    /// The source offset of each `raw` byte, when spans were cut.
    source: Vec<usize>,
}

/// A span v12 removed: `[start, end)` in the source.
#[derive(Debug, Clone, Copy)]
struct Hole {
    start: usize,
    end: usize,
}

fn char_len(src: &str, i: usize) -> usize {
    src[i..].chars().next().map_or(1, char::len_utf8)
}

fn space_at(src: &str, i: usize) -> bool {
    src[i..].chars().next().is_some_and(is_space)
}

/// `[^\n]` stops: LF and CR (`BREAKS`), or every regex line end (`LINE_ENDS`).
fn line_end_from(src: &str, q: usize, all: bool) -> usize {
    let b = src.as_bytes();
    let mut i = q;
    while i < b.len() {
        match b[i] {
            b'\n' | b'\r' => return i,
            0xE2 if all
                && b.get(i + 1) == Some(&0x80)
                && matches!(b.get(i + 2), Some(0xA8 | 0xA9)) =>
            {
                return i
            }
            _ => i += 1,
        }
    }
    b.len()
}

/// `skipCrLf`: past the CR and LF at `e`, else `min` characters on.
fn skip_crlf(src: &str, e: usize, min: bool) -> usize {
    let b = src.as_bytes();
    let mut n = e;
    if b.get(n) == Some(&b'\r') {
        n += 1;
    }
    if b.get(n) == Some(&b'\n') {
        n += 1;
    }
    if n == e && min && e < src.len() {
        e + char_len(src, e)
    } else if n == e && min {
        e + 1
    } else {
        n
    }
}

/// `holes`: the directives, plus the line comments v12 removed after them.
fn holes(src: &str, from: usize, directives: &[(usize, usize)]) -> Vec<Hole> {
    if directives.is_empty() && !src[from..].contains("%%") {
        return Vec::new();
    }
    let b = src.as_bytes();
    let n = src.len();
    let mut out = Vec::new();
    // A directive starting at `i`.
    let dir_at = |i: usize| {
        directives
            .binary_search_by_key(&i, |r| r.0)
            .ok()
            .map(|k| directives[k])
    };
    // The directive holding `e`, if any.
    let holding = |e: usize| {
        let k = directives.partition_point(|r| r.0 <= e);
        (k > 0 && directives[k - 1].1 > e).then(|| directives[k - 1])
    };
    // `i`, or the first offset after the directives that start there.
    let past = |mut i: usize| {
        while let Some(r) = dir_at(i) {
            if r.1 <= i {
                break;
            }
            i = r.1;
        }
        i
    };
    // Line ends as in the text with the directives cut out.
    let outside = |mut q: usize, all: bool| loop {
        let e = line_end_from(src, q, all);
        match holding(e) {
            Some(r) => q = r.1,
            None => return e,
        }
    };
    let mut ls = from;
    while ls < n {
        // `commentAt`.
        let mut q = past(ls);
        while q < n && space_at(src, q) {
            q = past(q + char_len(src, q));
        }
        let mut third = None;
        if b.get(q) == Some(&b'%') {
            let second = past(q + 1);
            if b.get(second) == Some(&b'%') {
                let t = past(second + 1);
                if t < n && b[t] != b'{' && b[t] != b'\n' && b[t] != b'\r' {
                    third = Some(t);
                }
            }
        }
        if let Some(t) = third {
            let e = skip_crlf(src, outside(t, false), false);
            out.push(Hole { start: ls, end: e });
            ls = e;
            continue;
        }
        let e = outside(ls, true);
        if e >= n {
            break;
        }
        ls = skip_crlf(src, e, true);
    }
    if directives.is_empty() {
        return out;
    }
    // `withDirectives`: the directives no comment swallowed, merged in source order.
    let mut all = Vec::with_capacity(out.len() + directives.len());
    let mut k = 0;
    for &(start, end) in directives {
        if start < from {
            continue;
        }
        while k < out.len() && out[k].end <= start {
            all.push(out[k]);
            k += 1;
        }
        if let Some(h) = out.get(k) {
            if h.start <= start && end <= h.end {
                continue;
            }
            if h.start <= start {
                all.push(*h);
                k += 1;
            }
        }
        all.push(Hole { start, end });
    }
    all.extend_from_slice(&out[k..]);
    all
}

/// `src` with `holes` (sorted by start, maybe overlapping) cut out, and each kept byte's
/// source offset.
fn cut(src: &str, holes: &[Hole]) -> (String, Vec<usize>) {
    let mut text = String::with_capacity(src.len());
    let mut map = Vec::with_capacity(src.len());
    let mut at = 0;
    let keep = |to: usize, at: &mut usize, text: &mut String, map: &mut Vec<usize>| {
        if to > *at {
            text.push_str(&src[*at..to]);
            map.extend(*at..to);
        }
    };
    for h in holes {
        keep(h.start, &mut at, &mut text, &mut map);
        if h.end > at {
            at = h.end;
        }
    }
    keep(src.len(), &mut at, &mut text, &mut map);
    (text, map)
}

/// `markTagQuotes`: the source offsets of the `"` of `="…"` inside `<tag …>`.
fn tag_quotes(src: &str, from: usize) -> Vec<usize> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let find = |c: u8, at: usize| {
        b[at.min(b.len())..]
            .iter()
            .position(|&x| x == c)
            .map(|p| p + at)
    };
    let mut gt: Option<usize> = None;
    let mut i = find(b'<', from);
    while let Some(lt) = i {
        if lt + 1 >= b.len() {
            break;
        }
        if !(b[lt + 1].is_ascii_alphanumeric() || b[lt + 1] == b'_') {
            i = find(b'<', lt + 1);
            continue;
        }
        if gt.is_none_or(|g| g < lt) {
            gt = find(b'>', lt);
        }
        let Some(g) = gt else { return out };
        let mut j = lt + 1;
        while j < g {
            if b[j] == b'=' && b.get(j + 1) == Some(&b'"') {
                let mut close = j + 2;
                while close < g && b[close] != b'"' {
                    close += 1;
                }
                if close >= g {
                    break;
                }
                out.push(j + 1);
                out.push(close);
                j = close + 1;
            } else {
                j += 1;
            }
        }
        i = find(b'<', g + 1);
    }
    out
}

/// `markDroppedSemicolons` over `t` (the text with comments and directives cut out): the
/// offsets in `t` of the `;` that `encodeEntities` cut off a `style…:…#…;` or `classDef…` line.
fn dropped_semicolons(t: &str, from: usize) -> Vec<usize> {
    let mut drops: Vec<usize> = Vec::new();
    if !t[from..].contains("style") && !t[from..].contains("classDef") {
        return drops;
    }
    let b = t.as_bytes();
    let mut ls = from;
    while ls <= t.len() {
        let le = line_end_from(t, ls, true);
        for word in ["style", "classDef"] {
            let Some(k) = t[ls..le].find(word).map(|k| k + ls) else {
                continue;
            };
            // `findHashAfterColon`: a space between the `:` and the `#` resets the colon.
            let mut colon = false;
            let mut hash = None;
            let mut j = k + word.len();
            while j < le {
                if drops.contains(&j) {
                    j += 1;
                    continue;
                }
                let c = b[j];
                if c == b':' {
                    colon = true;
                } else if c == b'#' && colon {
                    hash = Some(j);
                    break;
                } else if space_at(t, j) {
                    colon = false;
                }
                j += char_len(t, j);
            }
            let Some(hash) = hash else { continue };
            let mut j = le;
            while j > hash + 1 {
                j -= 1;
                if b[j] == b';' && !drops.contains(&j) {
                    drops.push(j);
                    break;
                }
            }
        }
        if le >= t.len() {
            break;
        }
        ls = le
            + if b[le] == b'\r' && b.get(le + 1) == Some(&b'\n') {
                2
            } else {
                char_len(t, le)
            };
    }
    drops
}

impl View {
    /// `sourceView(src, from, directives)` and the lexer's text.
    pub(crate) fn new(src: &str, from: usize, directives: &[(usize, usize)]) -> View {
        let mut removed = holes(src, from, directives);
        if src[from..].contains(';')
            && (!removed.is_empty()
                || src[from..].contains("style")
                || src[from..].contains("classDef"))
        {
            let (pre, map) = cut(src, &removed);
            let local = map.iter().position(|&s| s >= from).unwrap_or(pre.len());
            let drops: Vec<usize> = dropped_semicolons(&pre, local)
                .into_iter()
                .map(|i| map[i])
                .collect();
            if !drops.is_empty() {
                for d in drops {
                    if !removed.iter().any(|h| h.start <= d && d < h.end) {
                        removed.push(Hole {
                            start: d,
                            end: d + 1,
                        });
                    }
                }
                removed.sort_by_key(|h| h.start);
            }
        }
        let quotes = tag_quotes(src, from);
        let (raw, source) = if removed.is_empty() {
            (src.to_string(), Vec::new())
        } else {
            cut(src, &removed)
        };
        let mut quoted = Vec::new();
        if !quotes.is_empty() {
            quoted = vec![false; raw.len()];
            if source.is_empty() {
                for q in quotes {
                    quoted[q] = true;
                }
            } else {
                for (i, s) in source.iter().enumerate() {
                    if quotes.binary_search(s).is_ok() {
                        quoted[i] = true;
                    }
                }
            }
        }
        let mut text = raw.as_bytes().to_vec();
        for c in &mut text {
            if *c == b'\r' {
                *c = b'\n';
            }
        }
        // `entityPlaceholders`: `#(\w+);`.
        let mut i = 0;
        while i < text.len() {
            if text[i] == b'#' {
                let mut j = i + 1;
                while j < text.len() && (text[j].is_ascii_alphanumeric() || text[j] == b'_') {
                    j += 1;
                }
                if j > i + 1 && text.get(j) == Some(&b';') {
                    text[i] = 1;
                    text[j] = 2;
                    i = j + 1;
                    continue;
                }
            }
            i += 1;
        }
        text.push(b'\n');
        View {
            raw,
            text,
            quoted,
            source,
        }
    }

    /// The view offset of source offset `from` (spans are cut at or after it).
    pub(crate) fn local(&self, from: usize) -> usize {
        if self.source.is_empty() {
            from
        } else {
            self.source
                .iter()
                .position(|&s| s >= from)
                .unwrap_or(self.raw.len())
        }
    }

    /// The source offset of view offset `i` (the end of the source past the end).
    pub(crate) fn source_offset(&self, i: usize, src_len: usize) -> usize {
        if self.source.is_empty() {
            i.min(src_len)
        } else {
            self.source.get(i).copied().unwrap_or(src_len)
        }
    }

    fn adjacent(&self, i: usize) -> bool {
        self.source.is_empty() || self.source[i + 1] == self.source[i] + 1
    }

    /// `cook`: the text v12's parser saw for `raw[start..end]`, entity placeholders decoded
    /// back to `&name;` / `&#123;`, CRLF as LF, tag quotes as `'`.
    pub(crate) fn cook(&self, start: usize, end: usize) -> String {
        let s = &self.raw[start..end];
        let quoted = !self.quoted.is_empty() && self.quoted[start..end].contains(&true);
        if !quoted && !s.contains(['\r', '#']) {
            return s.to_string();
        }
        let b = self.raw.as_bytes();
        let mut out = String::with_capacity(s.len());
        let mut i = start;
        let mut run = start;
        while i < end {
            let c = b[i];
            if !self.quoted.is_empty() && self.quoted[i] {
                out.push_str(&self.raw[run..i]);
                out.push('\'');
                i += 1;
                run = i;
            } else if c == b'\r' {
                out.push_str(&self.raw[run..i]);
                out.push('\n');
                if b.get(i + 1) == Some(&b'\n') && self.adjacent(i) {
                    i += 1;
                }
                i += 1;
                run = i;
            } else if c == b'#' {
                let mut j = i + 1;
                while j < end && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
                if j > i + 1 && j < end && b[j] == b';' {
                    out.push_str(&self.raw[run..i]);
                    entity_ref(&mut out, &self.raw[i + 1..j]);
                    i = j + 1;
                    run = i;
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        out.push_str(&self.raw[run..end.max(run)]);
        out
    }
}

/// `entityRef`: `#name;` as v12 drew it, `&#123;` or `&name;`; a name core cannot decode
/// stays `#name;`.
fn entity_ref(out: &mut String, name: &str) {
    if name.bytes().all(|c| c.is_ascii_digit()) {
        out.push_str("&#");
        out.push_str(name);
        out.push(';');
        return;
    }
    let r = format!("&{name};");
    if entity_at(&r, 0, false).is_some() {
        out.push_str(&r);
    } else {
        out.push('#');
        out.push_str(name);
        out.push(';');
    }
}
