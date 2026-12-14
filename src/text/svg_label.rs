//! Mermaid's `createText` with `htmlLabels: false`: a label set as SVG
//! `<text>`, one `text-outer-tspan` per line and one `text-inner-tspan` per
//! word, wrapped by `createFormattedText` and measured the way Chromium
//! reports `getComputedTextLength` and `getBBox` for Liberation Sans (the
//! Arial Chromium falls back to) or Liberation Mono.

use super::{Face, Fallback, FontStyle};
use crate::c4::label::{attr32, f32r, Rect32};
use crate::font_metrics as m;
use crate::font_metrics_svg as s;

/// A word and its style (`normal`, `strong` or `em`).
pub(crate) type Word = (String, FontStyle);

/// The line height of `createFormattedText`, in em.
const LINE_HEIGHT: f64 = 1.1;

/// Horizontal metrics of a line of runs, from the line start, and its
/// vertical extent around the baseline (top is negative).
#[derive(Debug, Clone, Copy, Default)]
struct Line {
    advance: f64,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

/// Advance (2048 em units) and ink extents (xMin, xMax, yMin, yMax) of `c`.
fn glyph(c: char, style: FontStyle, mono: bool, fallback: &mut Fallback) -> (f64, [f64; 4]) {
    let code = c as u32;
    let i = code
        .checked_sub(m::FIRST)
        .map(|i| i as usize)
        .filter(|&i| i < m::REGULAR_ADVANCE.len());
    let blank = (0x200B..=0x200D).contains(&code) || code == 0xFEFF;
    if mono {
        // Every Liberation Mono glyph advances 1229/2048 em; its ink stays
        // within the advance and the font's ascent and descent.
        return if blank {
            (0.0, [0.0; 4])
        } else {
            (1229.0, [0.0; 4])
        };
    }
    let ink = |e: (i16, i16, i16, i16)| [e.0, e.1, e.2, e.3].map(f64::from);
    match i {
        Some(i) => match style {
            FontStyle::Bold | FontStyle::BoldItalic => (
                f64::from(m::BOLD_ADVANCE[i]),
                ink(crate::c4::bold_metrics::BOLD_EXTENT[i]),
            ),
            FontStyle::Italic => {
                let (x0, x1) = crate::class::ink::ITALIC_HEXTENT[i];
                let (y0, y1) = s::ARIAL_EXTENT[i];
                (f64::from(m::ITALIC_ADVANCE[i]), ink((x0, x1, y0, y1)))
            }
            FontStyle::Regular => {
                let (x0, x1) = s::ARIAL_HEXTENT[i];
                let (y0, y1) = s::ARIAL_EXTENT[i];
                (f64::from(m::REGULAR_ADVANCE[i]), ink((x0, x1, y0, y1)))
            }
        },
        None => {
            // SVG text sets `<em><strong>` as bold.
            let style = if style == FontStyle::BoldItalic {
                FontStyle::Bold
            } else {
                style
            };
            fallback.glyph(code, Face::Sans(style))
        }
    }
}

fn kern(a: char, b: char, style: FontStyle, mono: bool) -> f64 {
    if mono {
        return 0.0;
    }
    let table: &[(u8, u8, i16)] = match style {
        FontStyle::Regular => &m::REGULAR_KERN,
        FontStyle::Bold | FontStyle::BoldItalic => &m::BOLD_KERN,
        FontStyle::Italic => &m::ITALIC_KERN,
    };
    match (u8::try_from(a as u32), u8::try_from(b as u32)) {
        (Ok(a), Ok(b)) => table
            .binary_search_by(|k| (k.0, k.1).cmp(&(a, b)))
            .map_or(0.0, |i| f64::from(table[i].2)),
        _ => 0.0,
    }
}

/// Measures the words of one line, each set as a text node of its own
/// (later words start with a space), the way Chromium shapes them: each
/// run's advance rounded up to 1/64 px, kerning across runs of one face
/// given to the earlier run, ink rounded out to whole pixels.
fn line(words: &[Word], size: f64, mono: bool) -> Line {
    let f = (f32r(size) * 64.0).floor() / 64.0;
    let px = f / 2048.0;
    let (ascent, descent) = if mono {
        (1705.0, 615.0)
    } else {
        (s::ARIAL_ASCENT, s::ARIAL_DESCENT)
    };
    let mut out = Line {
        top: -(ascent * px).round(),
        bottom: (descent * px).round(),
        ..Line::default()
    };
    let mut any = false;
    let runs: Vec<(String, FontStyle)> = words
        .iter()
        .enumerate()
        .map(|(i, (w, st))| {
            let w = decode(w);
            (if i == 0 { w } else { format!(" {w}") }, *st)
        })
        .collect();
    for (i, (run, style)) in runs.iter().enumerate() {
        let style = *style;
        let mut units = 0.0;
        let mut prev: Option<char> = None;
        let mut fallback = Fallback::default();
        for c in run.chars() {
            any |= c != ' ';
            if let Some(p) = prev {
                units += kern(p, c, style, mono);
            }
            let (advance, [x0, x1, y0, y1]) = glyph(c, style, mono, &mut fallback);
            if x0 != x1 {
                let o = out.advance + units * px;
                // Ink a hair past a pixel boundary snaps back to it.
                out.left = out.left.min(o + (x0 * px + 0.01).floor());
                out.right = out.right.max(o + (x1 * px - 0.01).ceil());
            }
            if y0 != 0.0 || y1 != 0.0 {
                out.top = out.top.min((-y1 * px).floor());
                out.bottom = out.bottom.max((-y0 * px).ceil());
            }
            units += advance;
            prev = Some(c);
        }
        if let (Some(p), Some((next, next_style))) = (prev, runs.get(i + 1)) {
            if *next_style == style {
                if let Some(n) = next.chars().next() {
                    units += kern(p, n, style, mono);
                }
            }
        }
        out.advance += ((units * px * 64.0) - 1e-6).ceil() / 64.0;
    }
    out.right = out.right.max(out.advance);
    if !any {
        out.top = 0.0;
        out.bottom = 0.0;
    }
    out
}

/// `getComputedTextLength` of a line.
pub(crate) fn line_width(words: &[Word], size: f64, mono: bool) -> f64 {
    f32r(line(words, size, mono).advance)
}

/// Mermaid's `nonMarkdownToLines`: lines split at `\n` (escaped or not) and
/// `<br>`, words at white space, each tag a word of its own.
pub(crate) fn non_markdown_lines(text: &str) -> Vec<Vec<Word>> {
    let mut lines = Vec::new();
    let mut rest = text;
    loop {
        let mut cut = None;
        for (i, c) in rest.char_indices() {
            if c == '\n' {
                cut = Some((i, 1));
                break;
            }
            if rest[i..].starts_with("\\n") {
                cut = Some((i, 2));
                break;
            }
            if c == '<' {
                let b = &rest.as_bytes()[i..];
                if b.len() >= 3 && b[1..3].eq_ignore_ascii_case(b"br") {
                    let mut j = 3;
                    while b.get(j).is_some_and(u8::is_ascii_whitespace) {
                        j += 1;
                    }
                    if b.get(j) == Some(&b'/') {
                        j += 1;
                    }
                    if b.get(j) == Some(&b'>') {
                        cut = Some((i, j + 1));
                        break;
                    }
                }
            }
        }
        let (l, next) = match cut {
            Some((i, n)) => (&rest[..i], Some(&rest[i + n..])),
            None => (rest, None),
        };
        lines.push(
            words(l.trim())
                .into_iter()
                .map(|w| (w, FontStyle::Regular))
                .collect(),
        );
        match next {
            Some(n) => rest = n,
            None => break,
        }
    }
    lines
}

/// `line.match(/<[^>]+>|[^\s<>]+/g)`.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some(&(i, c)) = chars.peek() {
        if c == '<' {
            if let Some(end) = line[i + 1..].find('>').filter(|&e| e > 0) {
                out.push(line[i..i + 1 + end + 1].to_string());
                while chars.peek().is_some_and(|&(j, _)| j <= i + 1 + end) {
                    chars.next();
                }
                continue;
            }
            chars.next();
            continue;
        }
        if c.is_whitespace() || c == '>' {
            chars.next();
            continue;
        }
        let start = i;
        let mut end = line.len();
        while let Some(&(j, c)) = chars.peek() {
            if c.is_whitespace() || c == '<' || c == '>' {
                end = j;
                break;
            }
            chars.next();
        }
        out.push(line[start..end].to_string());
    }
    out
}

/// `splitLineToFitWidth`: words go on a line while it fits; a word wider
/// than the line is split by characters.
fn split_line(words: &[Word], fits: &dyn Fn(&[Word]) -> bool) -> Vec<Vec<Word>> {
    let mut lines = Vec::new();
    let mut queue: std::collections::VecDeque<Word> = words.iter().cloned().collect();
    let mut current: Vec<Word> = Vec::new();
    while let Some(word) = queue.pop_front() {
        let mut candidate = current.clone();
        candidate.push(word.clone());
        if fits(&candidate) {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
            queue.push_front(word);
        } else if !word.0.is_empty() {
            let chars: Vec<char> = word.0.chars().collect();
            let mut used = String::new();
            let mut n = 0;
            while n < chars.len() {
                let mut next = used.clone();
                next.push(chars[n]);
                if !fits(&[(next.clone(), word.1)]) {
                    break;
                }
                used = next;
                n += 1;
            }
            if n == 0 {
                used.push(chars[0]);
                n = 1;
            }
            lines.push(vec![(used, word.1)]);
            let rest: String = chars[n..].iter().collect();
            if !rest.is_empty() {
                queue.push_front((rest, word.1));
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// `createFormattedText`'s lines: each line kept when it fits `width`, else
/// split to fit.
pub(crate) fn wrap(lines: Vec<Vec<Word>>, width: f64, size: f64, mono: bool) -> Vec<Vec<Word>> {
    let fits = |w: &[Word]| line_width(w, size, mono) <= width;
    let mut out = Vec::new();
    for l in lines {
        if fits(&l) {
            out.push(l);
        } else {
            out.extend(split_line(&l, &fits));
        }
    }
    out
}

/// `getBBox()` of the `<text>`: lines are centered on x = 0 when `middle`,
/// else start there.
pub(crate) fn bbox(lines: &[Vec<Word>], size: f64, mono: bool, middle: bool) -> Rect32 {
    let fs = f32r(size);
    let dy = f32r(f32r(LINE_HEIGHT) * fs);
    let mut out: Option<Rect32> = None;
    for (i, words) in lines.iter().enumerate() {
        if words.is_empty() {
            continue;
        }
        let y = attr32(i as f64 * LINE_HEIGHT - 0.1);
        let baseline = f32r(f32r(y * fs) + dy);
        let m = line(words, size, mono);
        let start = if middle { f32r(-m.advance / 2.0) } else { 0.0 };
        let r = Rect32::ltrb(
            f32r(start + m.left),
            f32r(baseline + m.top),
            f32r(start + m.right),
            f32r(baseline + m.bottom),
        );
        out = Some(out.map_or(r, |o| o.union(r)));
    }
    out.unwrap_or_default()
}

/// `decodeHTMLEntities` of `updateTextContentAndStyles`.
fn decode(text: &str) -> String {
    text.replace("&amp;", "\u{0}")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace('\u{0}', "&")
}

/// The `<tspan>` rows; `middle` adds `text-anchor="middle"` to each row,
/// `class` is the rows' extra class (`row` or `title-row`).
pub(crate) fn tspans(lines: &[Vec<Word>], middle: bool, class: &str) -> String {
    tspans_with(lines, middle, class, false)
}

/// `tspans`, with the first row's words flattened into one text node, as
/// setting its `textContent` leaves it (ER's `addText` for `&lt;`).
pub(crate) fn flat_tspans(lines: &[Vec<Word>], class: &str) -> String {
    tspans_with(lines, false, class, true)
}

fn tspans_with(lines: &[Vec<Word>], middle: bool, class: &str, flat: bool) -> String {
    let mut out = String::new();
    for (n, words) in lines.iter().enumerate() {
        if flat && n == 0 {
            let shown: String = words
                .iter()
                .enumerate()
                .map(|(i, (w, _))| {
                    if i == 0 {
                        decode(w)
                    } else {
                        format!(" {}", decode(w))
                    }
                })
                .collect();
            out.push_str(&format!(
                r#"<tspan class="text-outer-tspan {class}" x="0" y="-0.1em" dy="1.1em">"#
            ));
            crate::dom::escape_text(&shown, &mut out);
            out.push_str("</tspan>");
            continue;
        }
        out.push_str(&format!(
            r#"<tspan class="text-outer-tspan {class}" x="0" y="{}em" dy="1.1em""#,
            crate::dom::js_num(n as f64 * LINE_HEIGHT - 0.1)
        ));
        if middle {
            out.push_str(r#" text-anchor="middle""#);
        }
        out.push('>');
        for (i, (w, style)) in words.iter().enumerate() {
            let fs = if *style == FontStyle::Italic {
                "italic"
            } else {
                "normal"
            };
            let fw = if *style == FontStyle::Bold {
                "bold"
            } else {
                "normal"
            };
            let shown = decode(w);
            let mut text = String::new();
            if i == 0 {
                crate::dom::escape_text(&shown, &mut text);
            } else {
                crate::dom::escape_text(&format!(" {shown}"), &mut text);
            }
            out.push_str(&format!(
                r#"<tspan font-style="{fs}" class="text-inner-tspan" font-weight="{fw}">{text}</tspan>"#
            ));
        }
        out.push_str("</tspan>");
    }
    out
}

/// `markdownToLines`: `marked`'s paragraphs as lines of styled words.
pub(crate) fn markdown_lines(text: &str) -> Vec<Vec<Word>> {
    // `preprocessMarkdown`: blank lines collapse.
    let mut t = text.replace("<br/>", "\n");
    while t.contains("\n\n") {
        t = t.replace("\n\n", "\n");
    }
    let t = t.trim_matches('\n');
    // A bullet list is not a paragraph: its source is one word.
    if ["- ", "* ", "+ "].iter().any(|m| t.starts_with(m)) {
        return vec![vec![(t.trim_end().to_string(), FontStyle::Regular)]];
    }
    let mut lines: Vec<Vec<Word>> = vec![Vec::new()];
    for seg in crate::flowchart::neo::parse_markdown(t) {
        match seg {
            crate::flowchart::neo::Seg::Text(t, style) => {
                // `markdownToLines` gives a word one type: strong wins.
                let style = if style == FontStyle::BoldItalic {
                    FontStyle::Bold
                } else {
                    style
                };
                for (k, part) in t.split('\n').enumerate() {
                    if k > 0 {
                        lines.push(Vec::new());
                    }
                    let line = lines.last_mut().expect("at least one line");
                    line.extend(
                        part.split(' ')
                            .filter(|w| !w.is_empty())
                            .map(|w| (w.to_string(), style)),
                    );
                }
            }
            crate::flowchart::neo::Seg::Tag(_) => {}
            crate::flowchart::neo::Seg::Break => lines.push(Vec::new()),
        }
    }
    lines
}

/// `v` in single precision, rounded toward zero.
fn f32_down(v: f64) -> f64 {
    let f = v as f32;
    let d = f64::from(f);
    if d.abs() > v.abs() {
        f64::from(f32::from_bits(f.to_bits() - 1))
    } else {
        d
    }
}

/// The size `getBBox()` gives the group of a label drawn with its
/// background, 2px around the text: single precision, and a background
/// reaching above the text's origin loses the half unit its height would
/// round up (measured).
pub(crate) fn background_size(bbox: &Rect32) -> (f64, f64) {
    if bbox.y - 2.0 < 0.0 {
        (f32_down(bbox.w + 4.0), f32_down(bbox.h + 4.0))
    } else {
        (f32r(bbox.w + 4.0), f32r(bbox.h + 4.0))
    }
}

/// `text.replace(/<br\s*\/?>/g, "<br/>")`.
fn br_to_break(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("<br") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 3..];
        let ws = after.len() - after.trim_start().len();
        let mut tail = &after[ws..];
        tail = tail.strip_prefix('/').unwrap_or(tail);
        if let Some(t) = tail.strip_prefix('>') {
            out.push_str("<br/>");
            rest = t;
        } else {
            out.push_str("<br");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// `createText` with `useHtmlLabels` off: the lines of `text` (Markdown
/// or plain), wrapped at `wrap`, and the `<text>`'s `getBBox()`.
pub(crate) fn layout(
    text: &str,
    markdown: bool,
    wrap: f64,
    size: f64,
    mono: bool,
    middle: bool,
) -> (Vec<Vec<Word>>, Rect32) {
    let text = br_to_break(text);
    let lines = if markdown {
        markdown_lines(&text)
    } else {
        non_markdown_lines(&crate::purify::sanitize(&text))
    };
    let lines = self::wrap(lines, wrap, size, mono);
    let bbox = bbox(&lines, size, mono, middle);
    (lines, bbox)
}

/// The `<g>` `createFormattedText` builds: the background rectangle (`rect`
/// is its attributes after the class) and the `<text>`, with `text_attrs`
/// after its `style`.
pub(crate) fn group(
    lines: &[Vec<Word>],
    middle: bool,
    rect: &str,
    text_style: &str,
    text_attrs: &str,
) -> String {
    let mut style = String::new();
    crate::dom::escape_attr(text_style, &mut style);
    format!(
        r#"<g><rect class="background"{rect}></rect><text y="-10.1"{} style="{style}"{text_attrs}>{}</text></g>"#,
        if middle {
            r#" text-anchor="middle""#
        } else {
            ""
        },
        tspans(lines, middle, "row")
    )
}

#[cfg(test)]
mod tests {
    use super::{bbox, FontStyle};

    fn one(text: &str, style: FontStyle) -> (f64, f64) {
        let b = bbox(&[vec![(text.to_string(), style)]], 14.0, false, false);
        (b.w, b.h)
    }

    #[test]
    fn glyphs_past_latin_match_chromium() {
        // getBBox() of a 14px label, as Chromium reports it.
        assert_eq!(one("•", FontStyle::Regular), (5.0, 15.999_999_046_325_684));
        assert_eq!(one("😀", FontStyle::Regular), (18.0, 17.0));
        assert_eq!(one("hẽ😀", FontStyle::Bold), (34.337_890_625, 17.0));
        assert_eq!(one("ぼ", FontStyle::Regular).0, 15.0);
    }
}
