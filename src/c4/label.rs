//! Text measurement for C4 diagrams, and the stacked element label Mermaid's
//! `c4LabelHelper` draws (name, stereotype and description sections).
//!
//! The labels are SVG text set in `"Open Sans", sans-serif`, which resolves to
//! Liberation Sans (Arial) in the browser Mermaid's output is compared with.
//! Chromium shapes each text node at the font size floored to 1/64 px, rounds
//! each run's advance up to 1/64 px, and reports bounding boxes as `float`
//! rectangles; the arithmetic below follows that.

use super::bold_metrics::BOLD_EXTENT;
use crate::font_metrics as m;
use crate::font_metrics_svg as s;

/// Rounds to the nearest `f32`, as Chromium stores geometry.
pub(crate) fn f32r(v: f64) -> f64 {
    v as f32 as f64
}

/// A number written to an attribute (as JavaScript spells it) and read back
/// by Blink's SVG number parser, which accumulates the digits in `float`.
pub(crate) fn attr32(v: f64) -> f64 {
    f64::from(parse_f32(&crate::dom::js_num(v)))
}

/// Blink's `GenericParseNumber` for `float`.
fn parse_f32(s: &str) -> f32 {
    let b = s.as_bytes();
    let mut i = 0;
    let mut sign = 1.0_f32;
    match b.first() {
        Some(b'+') => i += 1,
        Some(b'-') => {
            sign = -1.0;
            i += 1;
        }
        _ => {}
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut integer = 0.0_f32;
    let mut multiplier = 1.0_f32;
    for &d in b[start..i].iter().rev() {
        integer += multiplier * f32::from(d - b'0');
        multiplier *= 10.0;
    }
    let mut decimal = 0.0_f32;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let mut frac = 1.0_f32;
        while i < b.len() && b[i].is_ascii_digit() {
            frac *= 0.1;
            decimal += f32::from(b[i] - b'0') * frac;
            i += 1;
        }
    }
    let mut number = (integer + decimal) * sign;
    if matches!(b.get(i), Some(b'e' | b'E')) {
        if let Ok(e) = s[i + 1..].parse::<i32>() {
            number *= 10f64.powi(e) as f32;
        }
    }
    number
}

/// A `float` rectangle, as `getBBox()` returns it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Rect32 {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect32 {
    pub fn ltrb(l: f64, t: f64, r: f64, b: f64) -> Self {
        Rect32 {
            x: f32r(l),
            y: f32r(t),
            w: f32r(r - l),
            h: f32r(b - t),
        }
    }

    pub fn right(&self) -> f64 {
        f32r(self.x + self.w)
    }

    pub fn bottom(&self) -> f64 {
        f32r(self.y + self.h)
    }

    pub fn union(self, o: Rect32) -> Rect32 {
        Rect32::ltrb(
            self.x.min(o.x),
            self.y.min(o.y),
            self.right().max(o.right()),
            self.bottom().max(o.bottom()),
        )
    }

    /// The rectangle moved by a `translate(tx, ty)` read from an attribute.
    pub fn translate(self, tx: f64, ty: f64) -> Rect32 {
        Rect32 {
            x: f32r(attr32(tx) + self.x),
            y: f32r(attr32(ty) + self.y),
            ..self
        }
    }
}

/// The size a font is shaped at: floored to 1/64 px.
fn shaped_size(size: f64) -> f64 {
    (f32r(size) * 64.0).floor() / 64.0
}

/// Advance (2048 em units) and ink extents (xMin, xMax, yMin, yMax) of `c`.
fn glyph(c: char, bold: bool) -> (f64, (i16, i16, i16, i16)) {
    let code = c as u32;
    let i = code
        .checked_sub(m::FIRST)
        .map(|i| i as usize)
        .filter(|&i| i < m::REGULAR_ADVANCE.len());
    match i {
        Some(i) if bold => (f64::from(m::BOLD_ADVANCE[i]), BOLD_EXTENT[i]),
        Some(i) => {
            let (x0, x1) = s::ARIAL_HEXTENT[i];
            let (y0, y1) = s::ARIAL_EXTENT[i];
            (f64::from(m::REGULAR_ADVANCE[i]), (x0, x1, y0, y1))
        }
        None if (0x200B..=0x200D).contains(&code) || code == 0xFEFF => (0.0, (0, 0, 0, 0)),
        None if code >= 0x2E80 => (2048.0, (0, 0, 0, 0)),
        None => (1139.0, (0, 0, 0, 0)),
    }
}

fn kern(a: char, b: char, bold: bool) -> f64 {
    let table: &[(u8, u8, i16)] = if bold {
        &m::BOLD_KERN
    } else {
        &m::REGULAR_KERN
    };
    match (u8::try_from(a as u32), u8::try_from(b as u32)) {
        (Ok(a), Ok(b)) => table
            .binary_search_by(|k| (k.0, k.1).cmp(&(a, b)))
            .map_or(0.0, |i| f64::from(table[i].2)),
        _ => 0.0,
    }
}

/// Horizontal metrics of a line of text runs (text nodes): the advance, and
/// the ink rounded out to pixels, both from the line start.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Line {
    pub advance: f64,
    pub left: f64,
    pub right: f64,
    /// Vertical extent around the baseline (top is negative).
    pub top: f64,
    pub bottom: f64,
}

/// Measures runs set one after the other (each a text node of its own).
pub(super) fn line<'a>(runs: impl IntoIterator<Item = &'a str>, size: f64, bold: bool) -> Line {
    let f = shaped_size(size);
    let px = f / 2048.0;
    let mut out = Line {
        top: -(s::ARIAL_ASCENT * px).round(),
        bottom: (s::ARIAL_DESCENT * px).round(),
        ..Line::default()
    };
    let mut any = false;
    let runs: Vec<&str> = runs.into_iter().collect();
    for (i, run) in runs.iter().enumerate() {
        let mut units = 0.0;
        let mut prev: Option<char> = None;
        for c in run.chars() {
            any |= c != ' ';
            if let Some(p) = prev {
                units += kern(p, c, bold);
            }
            let (advance, (x0, x1, y0, y1)) = glyph(c, bold);
            if x0 != x1 {
                let o = out.advance + units * px;
                out.left = out.left.min(o + (f64::from(x0) * px).floor());
                out.right = out.right.max(o + (f64::from(x1) * px).ceil());
            }
            if y0 != 0 || y1 != 0 {
                out.top = out.top.min((-f64::from(y1) * px).floor());
                out.bottom = out.bottom.max((-f64::from(y0) * px).ceil());
            }
            units += advance;
            prev = Some(c);
        }
        // Kerning applies across text nodes, to the earlier one.
        if let (Some(p), Some(n)) = (prev, runs.get(i + 1).and_then(|r| r.chars().next())) {
            units += kern(p, n, bold);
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

/// SVG text without `xml:space`: white space runs become one space, and the
/// ends are trimmed.
pub(super) fn collapse(text: &str) -> String {
    text.split([' ', '\t', '\n', '\r'])
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Mermaid's `calculateTextDimensions` (width and height), for Arial.
pub(super) fn text_dimensions(text: &str, size: f64, bold: bool) -> (f64, f64) {
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let (mut width, mut height) = (0.0_f64, 0.0);
    for l in crate::text::split_breaks(text) {
        let l = if l.is_empty() {
            "\u{200b}".to_string()
        } else {
            collapse(l)
        };
        let m = line([l.as_str()], size, bold);
        let w = m.right - m.left;
        width = width.max(w).round();
        let h = if l.is_empty() { 0.0 } else { m.bottom - m.top };
        height += h.round();
    }
    (width, height)
}

/// Mermaid's `calculateTextWidth`.
pub(super) fn text_width(text: &str, size: f64, bold: bool) -> f64 {
    text_dimensions(text, size, bold).0
}

/// Mermaid's `calculateTextHeight`.
pub(super) fn text_height(text: &str, size: f64, bold: bool) -> f64 {
    text_dimensions(text, size, bold).1
}

/// One section of an element label.
pub(super) struct Section {
    pub class: &'static str,
    /// Lines of words, each word a `tspan` (later words start with a space).
    pub lines: Vec<Vec<String>>,
    pub tx: f64,
    pub ty: f64,
}

/// A laid out `c4LabelHelper` label.
pub(super) struct Label {
    pub sections: Vec<Section>,
    pub total_width: f64,
    pub total_height: f64,
    /// `labelEl.getBBox()`.
    pub bbox: Rect32,
}

/// Mermaid's `nonMarkdownToLines`.
fn non_markdown_lines(text: &str) -> Vec<Vec<String>> {
    let mut lines = Vec::new();
    let mut rest = text;
    loop {
        // Split on `\n` (escaped or not) and `<br>` in any case.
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
                    while b.get(j).is_some_and(|c| c.is_ascii_whitespace()) {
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
        let (line, next) = match cut {
            Some((i, n)) => (&rest[..i], Some(&rest[i + n..])),
            None => (rest, None),
        };
        lines.push(words(line.trim()));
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

/// Width of a line of words as `getComputedTextLength` reports it.
fn words_width(words: &[String], size: f64, bold: bool) -> f64 {
    line(tspans(words).iter().map(String::as_str), size, bold).advance
}

/// The text of each word's `tspan`.
pub(super) fn tspans(words: &[String]) -> Vec<String> {
    words
        .iter()
        .enumerate()
        .map(|(i, w)| if i == 0 { w.clone() } else { format!(" {w}") })
        .collect()
}

/// Mermaid's `splitLineToFitWidth`.
fn split_line(words: &[String], fits: &dyn Fn(&[String]) -> bool) -> Vec<Vec<String>> {
    let mut lines = Vec::new();
    let mut queue: std::collections::VecDeque<String> = words.iter().cloned().collect();
    let mut current: Vec<String> = Vec::new();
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
        } else if !word.is_empty() {
            let chars: Vec<char> = word.chars().collect();
            let mut used = String::new();
            let mut n = 0;
            while n < chars.len() {
                let mut next = used.clone();
                next.push(chars[n]);
                if !fits(&[next.clone()]) {
                    break;
                }
                used = next;
                n += 1;
            }
            if n == 0 {
                used.push(chars[0]);
                n = 1;
            }
            lines.push(vec![used]);
            let rest: String = chars[n..].iter().collect();
            if !rest.is_empty() {
                queue.push_front(rest);
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Bounding box of a `createText` `<text>` whose lines are centred on x = 0.
fn text_box(lines: &[Vec<String>], size: f64, bold: bool) -> Option<Rect32> {
    let fs = f32r(size);
    let dy = f32r(f32r(1.1) * fs);
    let mut out: Option<Rect32> = None;
    for (i, words) in lines.iter().enumerate() {
        if words.is_empty() {
            continue;
        }
        let y = attr32(i as f64 * 1.1 - 0.1);
        let baseline = f32r(f32r(y * fs) + dy);
        let runs = tspans(words);
        let m = line(runs.iter().map(String::as_str), size, bold);
        let start = f32r(-m.advance / 2.0);
        let r = Rect32::ltrb(
            f32r(start + m.left),
            f32r(baseline + m.top),
            f32r(start + m.right),
            f32r(baseline + m.bottom),
        );
        out = Some(out.map_or(r, |o| o.union(r)));
    }
    out
}

/// Lays out a label from its sections: `(class, text, font size, bold)`.
/// Words wrap at `wrap_width`.
pub(super) fn c4_label(sections: &[(&'static str, String, f64, bool)], wrap_width: f64) -> Label {
    const GAP: f64 = 3.0;
    let mut laid = Vec::new();
    for (class, text, size, bold) in sections {
        let (size, bold) = (*size, *bold);
        // The width is checked while the word `tspan`s still carry
        // `font-weight="normal"`, which beats the bold the section inherits.
        let fits = |w: &[String]| words_width(w, size, false) <= wrap_width;
        let mut lines = Vec::new();
        for l in non_markdown_lines(text) {
            if fits(&l) {
                lines.push(l);
            } else {
                lines.extend(split_line(&l, &fits));
            }
        }
        let bbox = text_box(&lines, size, bold).unwrap_or_default();
        laid.push((
            Section {
                class,
                lines,
                tx: 0.0,
                ty: 0.0,
            },
            bbox,
        ));
    }
    let total_width = laid.iter().map(|(_, b)| b.w).fold(0.0, f64::max);
    let mut y = 0.0;
    let mut bbox: Option<Rect32> = None;
    for (section, b) in &mut laid {
        section.tx = total_width / 2.0 - b.x - b.w / 2.0;
        section.ty = y - b.y;
        y += b.h + GAP;
        let moved = b.translate(section.tx, section.ty);
        bbox = Some(bbox.map_or(moved, |o| o.union(moved)));
    }
    let total_height = if laid.is_empty() { 0.0 } else { y - GAP };
    Label {
        sections: laid.into_iter().map(|(s, _)| s).collect(),
        total_width,
        total_height,
        bbox: bbox.unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_match_chromium() {
        let w = |t: &[&str], size, bold| line(t.iter().copied(), size, bold);
        assert_eq!(w(&["System"], 14.0, true).advance, 49.8125);
        assert_eq!(
            w(
                &["inside", " the", " enterprise", " boundary"],
                11.48,
                false
            )
            .advance,
            154.3125
        );
        let l = w(&["[Software", " System]"], 10.5, false);
        assert_eq!((l.advance, l.right), (85.203125, 85.283447265625));
        assert_eq!(w(&["AV", " To", " Wa"], 14.0, false).right, 60.662109375);
    }
}
