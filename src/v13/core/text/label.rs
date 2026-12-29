//! Label layout: `packages/core/src/text/label.ts` (DESIGN §5.3). A label's source becomes
//! lines of styled runs, measured with the table measurer, ready for `SvgWriter::label`.
//!
//! Ported: the plain fast paths (`plainLabel`, `wrapPlain`), the general path (`inline` with
//! the drawn tags, `<br>`, character references, emphasis, inline code and backslash escapes,
//! `tidy`, `wrap`, `split`, `finish`), markdown lines and bullets, inline links (`<a>` and
//! Markdown links, `link_label.rs`) and images (`<img>` and Markdown images with
//! `imageLabels`, else a `data:` payload drawn as `…`, `image_label.rs`) through
//! `LabelOptions::inline`, as are the boxes of formulas (`inline.rs`).

use std::rc::Rc;

use super::breaks::{break_at, line_breaks, piece_end, pieces};
use super::entities::entity_at;
use super::image_label::{img_tag_at, md_image_at, ImageContext, ImgFound};
use super::inline::{placeholder_index, InlineSpans};
use super::link_label::{apply_anchor, read_md_link, scan_anchor_at, LineMarks, LinkContext};
use super::measurer::{glyph_end, style, units_width, FontKey, Measurer, SMALLER};
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::svg::fragment::{InlineBox, LabelLink};
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::core::svg::{Attr, Attrs};

/// What a label's source may hold besides text (D562).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Markup {
    /// Character references, `<br>` and the drawn HTML tags.
    #[default]
    Plain,
    /// Plain, plus `**`, `*`, `__` and `_`.
    Emphasis,
    /// Emphasis, plus inline code, bullet items and backslash escapes.
    Markdown,
}

/// How `layout_label` lays a label out (`LabelOptions`).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct LabelOptions<'a> {
    pub markup: Markup,
    /// Style bits every run starts from.
    pub style: u32,
    /// Keep a word wider than the line whole on a line of its own.
    pub keep_words: bool,
    /// The render's inline spans (`ctx.inline`, [`RenderContext::inline`]): without them a
    /// label has no links or images. Pass `ctx.inline.tags_only()` (`tagsOnly`) where the
    /// TypeScript does.
    ///
    /// [`RenderContext::inline`]: crate::v13::core::pipeline::RenderContext
    pub inline: Option<&'a InlineSpans>,
}

/// A run of text drawn in one style.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Run {
    pub text: String,
    pub style: u32,
    /// Advance width in px.
    pub width: f64,
    /// `font-family: monospace` (inline code).
    mono: bool,
    /// `font-size` of sub- and superscript.
    font_size: Option<f64>,
    /// `dy`: the baseline shift from the run before.
    dy: Option<f64>,
    /// The inline link around the run.
    link: Option<Rc<LabelLink>>,
    /// An inline box (`kind: 'box'`): `text` is its source and `width` its width.
    boxed: Option<Rc<InlineBox>>,
}

impl Run {
    fn has_attrs(&self) -> bool {
        self.mono || self.font_size.is_some() || self.dy.is_some()
    }

    /// An inline box (`kind: 'box'`).
    pub(crate) fn is_box(&self) -> bool {
        self.boxed.is_some()
    }

    /// The inline box, for a box run.
    pub(crate) fn inline_box(&self) -> Option<&InlineBox> {
        self.boxed.as_deref()
    }

    /// A plain run of `text` in `style`, `width` wide (`{ text, style, width }`).
    pub(crate) fn plain(text: String, style: u32, width: f64) -> Run {
        Run {
            text,
            style,
            width,
            mono: false,
            font_size: None,
            dy: None,
            link: None,
            boxed: None,
        }
    }

    /// `{ ...run, text, width }`.
    pub(crate) fn with_text(&self, text: String, width: f64) -> Run {
        Run {
            text,
            width,
            ..self.clone()
        }
    }

    /// The inline link around the run (`link`).
    pub(crate) fn link(&self) -> Option<&LabelLink> {
        self.link.as_deref()
    }

    /// The run in the font of the text around it: `{ ...run, style: run.style & ~Style.Mono }`
    /// without its `font-family`.
    pub(crate) fn without_mono(mut self) -> Run {
        self.mono = false;
        self.style &= !style::MONO;
        self
    }

    /// Text without emphasis or attributes: drawn as plain text (`plainSingle`).
    pub(crate) fn is_plain(&self) -> bool {
        !self.is_box()
            && self.style & (style::BOLD | style::ITALIC | style::UNDERLINE | style::STRIKE) == 0
            && !self.has_attrs()
    }

    /// `spanAttrs`: the run's own attributes after `attrs` (its position).
    pub(crate) fn span_attrs<'a>(&'a self, attrs: &mut Attrs<'a>) {
        if self.is_plain() {
            return;
        }
        if self.mono {
            attrs.push(("font-family", Attr::Str("monospace")));
        }
        if let Some(s) = self.font_size {
            attrs.push(("font-size", Attr::Num(s)));
        }
        if let Some(d) = self.dy {
            attrs.push(("dy", Attr::Num(d)));
        }
        let bold = self.style & style::BOLD != 0;
        let italic = self.style & style::ITALIC != 0;
        let underline = self.style & style::UNDERLINE != 0;
        let strike = self.style & style::STRIKE != 0;
        if bold {
            attrs.push(("font-weight", Attr::Str("bold")));
        }
        if italic {
            attrs.push(("font-style", Attr::Str("italic")));
        }
        let deco = match (underline, strike) {
            (true, true) => Some("underline line-through"),
            (true, false) => Some("underline"),
            (false, true) => Some("line-through"),
            _ => None,
        };
        if let Some(d) = deco {
            attrs.push(("text-decoration", Attr::Str(d)));
        }
    }
}

/// A laid-out label (`MeasuredLabel`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct MeasuredLabel {
    /// Lines top to bottom; an empty line is an empty list.
    pub lines: Vec<Vec<Run>>,
    /// Offset of each line from the left edge of the box.
    pub indents: Vec<f64>,
    /// Width of each line, its indent included.
    pub widths: Vec<f64>,
    /// The widest line.
    pub width: f64,
    /// Height of the whole label.
    pub height: f64,
    /// Height of one line box.
    pub line_height: f64,
    /// From the top of a line box to its baseline.
    pub baseline: f64,
    /// Bullet items: the lines are drawn left-aligned.
    pub left: bool,
    /// From the top of the label to each line's baseline, when an inline box taller than the
    /// font grew a line (`baselines`).
    pub baselines: Option<Vec<f64>>,
}

impl MeasuredLabel {
    /// From the top of the label to the baseline of line `i`.
    pub(crate) fn baseline_of(&self, i: usize) -> f64 {
        match self.baselines.as_ref().and_then(|b| b.get(i)) {
            Some(&y) => y,
            None => i as f64 * self.line_height + self.baseline,
        }
    }

    /// Sets `height` and `baselines` from the lines and their boxes.
    pub(crate) fn measure_lines(&mut self) {
        (self.height, self.baselines) =
            match grown_baselines(&self.lines, self.baseline, self.line_height) {
                Some((at, height)) => (height, Some(at)),
                None => (self.lines.len() as f64 * self.line_height, None),
            };
    }
}

/// The shift of a run below the baseline, in em (D710).
fn shift_of(st: u32) -> f64 {
    if st & style::SUP != 0 {
        -0.4
    } else if st & style::SUB != 0 {
        0.3
    } else {
        0.0
    }
}

fn run(text: String, st: u32, width: f64, size: f64, from: f64) -> Run {
    let shift = shift_of(st);
    let mut r = Run {
        text,
        style: st,
        width,
        mono: false,
        font_size: None,
        dy: None,
        link: None,
        boxed: None,
    };
    if st & (style::MONO | style::SUB | style::SUP) != 0 || shift != from {
        r.mono = st & style::MONO != 0;
        if st & (style::SUB | style::SUP) != 0 {
            r.font_size = Some(size / SMALLER);
        }
        if shift != from {
            r.dy = Some((shift - from) * size);
        }
    }
    r
}

/// `measuredBox`; `boxes`: the label has inline boxes, which may grow its lines.
fn measured(
    lines: Vec<Vec<Run>>,
    indents: Vec<f64>,
    widths: Vec<f64>,
    m: &Measurer,
    font: &FontKey,
    left: bool,
    boxes: bool,
) -> MeasuredLabel {
    let metrics = m.metrics(font);
    let mut width = 0.0;
    for &w in &widths {
        if w > width {
            width = w;
        }
    }
    let grown = if boxes {
        grown_baselines(&lines, metrics.ascent, metrics.line_height)
    } else {
        None
    };
    let (height, baselines) = match grown {
        Some((at, h)) => (h, Some(at)),
        None => (lines.len() as f64 * metrics.line_height, None),
    };
    MeasuredLabel {
        height,
        lines,
        indents,
        widths,
        width,
        line_height: metrics.line_height,
        baseline: metrics.ascent,
        left,
        baselines,
    }
}

/// `grownBaselines`: each line's baseline and the label's height, when a box taller than the
/// font grows a line.
fn grown_baselines(lines: &[Vec<Run>], ascent: f64, line_height: f64) -> Option<(Vec<f64>, f64)> {
    let descent = line_height - ascent;
    let mut at = Vec::with_capacity(lines.len());
    let mut y = 0.0;
    let mut grown = false;
    for line in lines {
        let mut above = ascent;
        let mut below = descent;
        for b in line.iter().filter_map(|r| r.boxed.as_deref()) {
            above = js_max(above, b.baseline);
            below = js_max(below, b.height - b.baseline);
        }
        if above > ascent || below > descent {
            grown = true;
        }
        at.push(y + above);
        y += above + below;
    }
    grown.then_some((at, y))
}

/// `RE_SLOW`: anything that needs more than measuring once.
fn is_slow(t: &str) -> bool {
    t.contains([
        '<', '&', '*', '_', '`', '\\', '\n', '\r', '\t', '\u{ad}', '\u{200b}',
    ]) || t.contains("  ")
}

/// `RE_OTHER_SPACE`: white space other than the space.
fn has_other_space(t: &str) -> bool {
    t.chars().any(|c| c != ' ' && is_js_space(c))
}

/// `collapsed`: runs of spaces and tabs as one space.
fn collapsed(line: &str) -> String {
    if !line.contains('\t') && !line.contains("  ") {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut in_run = false;
    for c in line.chars() {
        if c == ' ' || c == '\t' {
            if !in_run {
                out.push(' ');
            }
            in_run = true;
        } else {
            out.push(c);
            in_run = false;
        }
    }
    out
}

/// `sourceLines`: `<br>`, CRLF and CR break, then LF.
fn source_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            if let Some(n) = br_len(&text[i..]) {
                out.push(std::mem::take(&mut cur));
                i += n;
                continue;
            }
        }
        if b[i] == b'\r' {
            out.push(std::mem::take(&mut cur));
            i += if b.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
            continue;
        }
        if b[i] == b'\n' {
            out.push(std::mem::take(&mut cur));
            i += 1;
            continue;
        }
        let c = text[i..].chars().next().unwrap_or(' ');
        cur.push(c);
        i += c.len_utf8();
    }
    out.push(cur);
    out
}

/// The length of `<br\s*\/?>` (case-insensitive) at the start of `t`.
fn br_len(t: &str) -> Option<usize> {
    if !t.get(..3)?.eq_ignore_ascii_case("<br") {
        return None;
    }
    let rest = &t[3..];
    let after = rest.trim_start_matches(is_js_space);
    let skipped = rest.len() - after.len();
    if after.starts_with('>') {
        Some(3 + skipped + 1)
    } else if after.starts_with("/>") {
        Some(3 + skipped + 2)
    } else {
        None
    }
}

/// One source line of a label; `bullet` is the nesting level of a bullet item.
struct SourceLine {
    source: String,
    bullet: Option<usize>,
}

const BULLETS: [&str; 2] = ["\u{2022} ", "\u{25e6} "];

/// `RE_BULLET`: `^([ \t]*)[-*] +(?=\S)`: the indent and the match length.
fn bullet_at(line: &str) -> Option<(usize, usize)> {
    let b = line.as_bytes();
    let indent = b.iter().take_while(|&&c| c == b' ' || c == b'\t').count();
    if !matches!(b.get(indent), Some(b'-' | b'*')) {
        return None;
    }
    let mut j = indent + 1;
    let spaces = b[j..].iter().take_while(|&&c| c == b' ').count();
    if spaces == 0 {
        return None;
    }
    j += spaces;
    line[j..]
        .chars()
        .next()
        .filter(|&c| !is_js_space(c))
        .map(|_| (indent, j))
}

/// `markdownLines`: blank lines dropped, common indent removed, bullet items found.
fn markdown_lines(text: &str) -> Vec<SourceLine> {
    let source = source_lines(text);
    let mut common = usize::MAX;
    for line in &source {
        if !js_trim(line).is_empty() {
            let lead = line.len() - line.trim_start_matches(is_js_space).len();
            common = common.min(lead);
        }
    }
    let mut out = Vec::new();
    let mut top: Option<usize> = None;
    for raw in &source {
        if js_trim(raw).is_empty() {
            continue;
        }
        let line = &raw[common.min(raw.len())..];
        match bullet_at(line) {
            None => out.push(SourceLine {
                source: line.to_string(),
                bullet: None,
            }),
            Some((indent, len)) => {
                let nested = top.is_some_and(|t| indent > t);
                if !nested {
                    top = Some(indent);
                }
                out.push(SourceLine {
                    source: line[len..].to_string(),
                    bullet: Some(usize::from(nested)),
                });
            }
        }
    }
    out
}

/// `layoutLabel`: lines of runs, wrapped greedily at `max_width` (`f64::INFINITY` wraps only
/// at explicit breaks).
pub(crate) fn layout_label(
    raw: &str,
    font: &FontKey,
    max_width: f64,
    m: &Measurer,
    options: LabelOptions<'_>,
) -> MeasuredLabel {
    let spans = options.inline.and_then(|i| i.extract(raw, font, m));
    let raw = spans.as_ref().map_or(raw, |s| &s.source);
    let text = js_trim(raw);
    if text.is_empty() {
        return measured(Vec::new(), Vec::new(), Vec::new(), m, font, false, false);
    }
    if spans.is_none() {
        if let Some((lines, indents, widths)) = plain_label(raw, text, font, max_width, m, options)
        {
            return measured(lines, indents, widths, m, font, false, false);
        }
    }
    let formulas = spans.as_ref().map_or(&[][..], |s| &s.boxes);
    let base = options.style;
    let mut lines = Vec::new();
    let mut indents = Vec::new();
    let mut widths = Vec::new();
    let mut tags = [0i32; 7];
    let mut left = false;
    let metrics = m.metrics(font);
    let mut img = options
        .inline
        .and_then(|i| i.image.as_ref())
        .map(|cfg| ImageContext {
            font_size: font.size,
            ascent: metrics.ascent,
            line_height: metrics.line_height,
            cfg,
            boxes: formulas.len(),
        });
    let mut link = options
        .inline
        .and_then(|i| i.link.as_ref())
        .map(LinkContext::new);
    let source = if options.markup == Markup::Markdown {
        markdown_lines(raw)
    } else {
        source_lines(text)
            .into_iter()
            .map(|source| SourceLine {
                source,
                bullet: None,
            })
            .collect()
    };
    for l in source {
        let env = Env {
            markup: options.markup,
            formulas,
            img: img.as_mut(),
            link: link.as_mut(),
        };
        let pieces = tidy(inline(&l.source, base, &mut tags, env, None));
        let indent = if l.bullet.is_some_and(|b| b > 0) {
            m.width(BULLETS[0], font, base)
        } else {
            0.0
        };
        let hang = match l.bullet {
            None => 0.0,
            Some(b) => {
                left = true;
                m.width(BULLETS[b], font, base)
            }
        };
        let mut wrapped = wrap(
            pieces,
            font,
            m,
            max_width - indent - hang,
            options.keep_words,
        );
        if let Some(b) = l.bullet {
            wrapped[0].insert(0, Piece::new(BULLETS[b].to_string(), base, None));
        }
        let n = wrapped.len();
        for (i, line) in wrapped.into_iter().enumerate() {
            let runs = finish(line, i < n - 1, font, m);
            let x = if i > 0 { indent + hang } else { indent };
            let w: f64 = runs.iter().map(|r| r.width).sum();
            lines.push(runs);
            indents.push(x);
            widths.push(x + w);
        }
    }
    let boxes = spans.is_some() || img.is_some_and(|i| i.boxes > 0);
    measured(lines, indents, widths, m, font, left, boxes)
}

type Laid = (Vec<Vec<Run>>, Vec<f64>, Vec<f64>);

/// `plainLabel`: a label laid out without the general path, or `None` for it.
fn plain_label(
    src: &str,
    text: &str,
    font: &FontKey,
    max: f64,
    m: &Measurer,
    options: LabelOptions<'_>,
) -> Option<Laid> {
    if is_slow(text) {
        let lines = clean_plain(text, options.markup)?;
        return wrap_plain_lines(&lines, font, max, m, options);
    }
    let md = options.markup == Markup::Markdown;
    if md && (bullet_at(text).is_some() || text.contains("](")) {
        return None;
    }
    let base = options.style;
    let width = m.width(text, font, base);
    if width <= max {
        return Some((
            vec![vec![run(text.to_string(), base, width, font.size, 0.0)]],
            vec![0.0],
            vec![width],
        ));
    }
    if (md && src != text) || has_other_space(text) {
        return None;
    }
    wrap_plain_lines(&[text.to_string()], font, max, m, options)
}

/// `cleanPlain`: a non-markdown label's source lines, or `None` when they hold markup.
fn clean_plain(text: &str, markup: Markup) -> Option<Vec<String>> {
    if markup == Markup::Markdown {
        return None;
    }
    let mut out = Vec::new();
    for raw in source_lines(text) {
        let line = collapsed(&raw);
        if has_other_space(&line) {
            return None;
        }
        let line = js_trim(&line).to_string();
        let marked = line.contains(['<', '&', '\u{ad}', '\u{200b}'])
            || (markup == Markup::Emphasis && line.contains(['*', '_']));
        if marked {
            return None;
        }
        out.push(line);
    }
    Some(out)
}

fn wrap_plain_lines(
    lines: &[String],
    font: &FontKey,
    max: f64,
    m: &Measurer,
    options: LabelOptions<'_>,
) -> Option<Laid> {
    let base = options.style;
    let mut out: Laid = (Vec::new(), Vec::new(), Vec::new());
    for line in lines {
        let mut emit = |t: &str, w: f64| {
            out.0.push(if t.is_empty() {
                Vec::new()
            } else {
                vec![run(t.to_string(), base, w, font.size, 0.0)]
            });
            out.1.push(0.0);
            out.2.push(w);
        };
        if line.is_empty() {
            emit("", 0.0);
        } else if !wrap_plain(line, font, max, m, options, &mut emit) {
            return None;
        }
    }
    Some(out)
}

/// `wrapPlain`: `wrap` and `finish` for a trimmed line of single-space separated words.
#[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN widths never fit, as in JavaScript.
fn wrap_plain(
    text: &str,
    font: &FontKey,
    max: f64,
    m: &Measurer,
    options: LabelOptions<'_>,
    out: &mut dyn FnMut(&str, f64),
) -> bool {
    let st = options.style;
    let size = m.size(font, st);
    let units = |from: usize, to: usize| m.units(&text[from..to], font, st);
    let width = |from: usize, to: usize| m.width(&text[from..to], font, st);
    let small = |t: &str| m.width(t, font, st);
    let space_units = m.units(" ", font, st);
    let space = units_width(space_units, size);
    let span = |u: f64, from: usize, to: usize| {
        let w = units_width(u, size);
        if w != 0.0 && !w.is_nan() {
            w
        } else {
            width(from, to)
        }
    };
    let mut line = 0.0;
    let mut start = 0;
    let mut end = 0;
    let mut acc = 0.0;
    let mut gap = 0.0;
    let mut part = 0;
    let mut brk = 0;
    let mut i = 0;
    while i < text.len() {
        if i >= part {
            part = piece_end(text, i);
        }
        brk = break_at(text, i, brk);
        let next = brk.min(part);
        let core = next - usize::from(text.as_bytes()[next - 1] == b' ');
        let core_units = units(i, core);
        let core_width = span(core_units, i, core);
        if !(line + core_width <= max) && line > 0.0 {
            out(&text[start..end], span(acc, start, end));
            start = i;
            line = 0.0;
            acc = 0.0;
            gap = 0.0;
        }
        if !options.keep_words && line == 0.0 && core_width > max {
            if end > start {
                return false;
            }
            // `splitWord`: the word's full lines, then the rest starts this line.
            let mut full = Vec::new();
            let rest = split(&text[i..next], st, &small, max, &mut full);
            let mut at = i;
            for chunk in &full {
                let to = at + chunk.len();
                out(&text[at..to], width(at, to));
                at = to;
            }
            start = i + (next - i) - rest.len();
            line = width(start, next);
            acc = units(start, core.max(start));
        } else {
            acc += gap + core_units;
            line += core_width
                + if next == core {
                    0.0
                } else if space != 0.0 {
                    space
                } else {
                    small(" ")
                };
        }
        gap = (next - core) as f64 * space_units;
        end = core;
        i = next;
    }
    out(&text[start..end], span(acc, start, end));
    true
}

/// A piece of a line in one style, with the link around it; an inline box's piece holds its
/// box.
#[derive(Debug, Clone)]
struct Piece {
    text: String,
    style: u32,
    link: Option<Rc<LabelLink>>,
    boxed: Option<Rc<InlineBox>>,
}

impl Piece {
    /// `mkPiece`.
    fn new(text: String, style: u32, link: Option<Rc<LabelLink>>) -> Piece {
        Piece {
            text,
            style,
            link,
            boxed: None,
        }
    }

    fn formula(formula: &Rc<InlineBox>, style: u32, link: Option<Rc<LabelLink>>) -> Piece {
        Piece {
            text: formula.text.clone(),
            style,
            link,
            boxed: Some(Rc::clone(formula)),
        }
    }
}

/// `boxAt`: the box that the character at `i` stands for, and the character's length.
fn formula_at<'f>(
    source: &str,
    i: usize,
    formulas: &'f [Rc<InlineBox>],
) -> Option<(&'f Rc<InlineBox>, usize)> {
    if formulas.is_empty() || source.as_bytes()[i] != 0xef {
        return None;
    }
    let c = source[i..].chars().next()?;
    Some((formulas.get(placeholder_index(c)?)?, c.len_utf8()))
}

/// The same link object (`===`), or both none.
fn same_link(a: &Option<Rc<LabelLink>>, b: &Option<Rc<LabelLink>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

const fn tag_bit(i: usize) -> u32 {
    [
        style::BOLD,
        style::ITALIC,
        style::SUB,
        style::SUP,
        style::UNDERLINE,
        style::STRIKE,
        0,
    ][i]
}

/// `formattingTagAt`: `<(\/?)(br|b|strong|…)(?:\s[^<>]*)?\/?>` (case-insensitive) at `at`:
/// whether it closes, the tag's style slot (`None` for `br`) and its length.
fn formatting_tag_at(s: &str, at: usize) -> Option<(bool, Option<usize>, usize)> {
    let b = s.as_bytes();
    if b.get(at) != Some(&b'<') {
        return None;
    }
    let mut i = at + 1;
    let close = b.get(i) == Some(&b'/');
    if close {
        i += 1;
    }
    let name_end = i + b[i..]
        .iter()
        .take_while(|c| c.is_ascii_alphabetic())
        .count();
    let name = s[i..name_end].to_ascii_lowercase();
    // The alternation `br|b|strong|i|em|sub|sup|u|ins|s|strike|del` tries each in order; a
    // shorter name matches only when what follows fits the rest of the pattern.
    const NAMES: [(&str, Option<usize>); 12] = [
        ("br", None),
        ("b", Some(0)),
        ("strong", Some(0)),
        ("i", Some(1)),
        ("em", Some(1)),
        ("sub", Some(2)),
        ("sup", Some(3)),
        ("u", Some(4)),
        ("ins", Some(4)),
        ("s", Some(5)),
        ("strike", Some(5)),
        ("del", Some(5)),
    ];
    for (n, slot) in NAMES {
        if !name.starts_with(n) {
            continue;
        }
        let mut j = i + n.len();
        // (?:\s[^<>]*)?
        if let Some(c) = s[j..].chars().next().filter(|&c| is_js_space(c)) {
            let k = j + c.len_utf8();
            let run = s[k..].find(['<', '>']).map_or(s.len(), |p| k + p);
            // The group is greedy; it backtracks to let `\/?>` match.
            let mut e = run;
            loop {
                if s[e..].starts_with("/>") {
                    return Some((close, slot, e + 2 - at));
                }
                if s[e..].starts_with('>') {
                    return Some((close, slot, e + 1 - at));
                }
                if e <= k {
                    break;
                }
                e -= 1;
                while !s.is_char_boundary(e) {
                    e -= 1;
                }
            }
        }
        if s[j..].starts_with('/') {
            j += 1;
        }
        if s[j..].starts_with('>') {
            return Some((close, slot, j + 1 - at));
        }
    }
    None
}

/// `emphasisAt`: the length of the emphasis mark `ch` at `i` when it opens or closes, given
/// the bits `marked` already open; 0 when it is text.
fn emphasis_at(source: &str, i: usize, ch: u8, marked: u32) -> usize {
    let b = source.as_bytes();
    let double = b.get(i + 1) == Some(&ch);
    let len = if double { 2 } else { 1 };
    let prev = source[..i].chars().next_back().unwrap_or(' ');
    let next = source[i + len..].chars().next().unwrap_or(' ');
    let opening = marked & (if double { style::BOLD } else { style::ITALIC }) == 0;
    let can = if opening {
        let mark = if double { [ch, ch].to_vec() } else { vec![ch] };
        let mark = std::str::from_utf8(&mark).unwrap_or("*");
        // `includes(mark, i + len + 1)`: past the next UTF-16 unit, which can only be all
        // of a character that could be the mark.
        let from = i + len + source[i + len..].chars().next().map_or(1, char::len_utf8);
        !is_js_space(next) && source.get(from..).is_some_and(|r| r.contains(mark))
    } else {
        !is_js_space(prev)
    };
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let intra = ch == b'_' && word(prev) && word(next);
    if can && !intra {
        len
    } else {
        0
    }
}

/// `InlineEnv`: a line's markup mode and the label's image and link state.
struct Env<'e, 'a> {
    markup: Markup,
    /// The boxes the label's placeholder characters stand for.
    formulas: &'e [Rc<InlineBox>],
    img: Option<&'e mut ImageContext<'a>>,
    link: Option<&'e mut LinkContext<'a>>,
}

/// The state of [`inline`] over one line.
struct Line<'s> {
    source: &'s str,
    base: u32,
    out: Vec<Piece>,
    text: String,
    style: u32,
    marked: u32,
    md_link: Option<Rc<LabelLink>>,
}

impl Line<'_> {
    /// `curLink`.
    fn cur_link(&self, link: Option<&LinkContext<'_>>) -> Option<Rc<LabelLink>> {
        self.md_link
            .clone()
            .or_else(|| link.and_then(|l| l.link.clone()))
    }

    /// `flush`.
    fn flush(&mut self, link: Option<&LinkContext<'_>>) {
        if self.text.is_empty() {
            return;
        }
        let l = self.cur_link(link);
        let text = std::mem::take(&mut self.text);
        self.out.push(Piece::new(text, self.style, l));
    }

    /// `restyle`.
    fn restyle(&mut self, tags: &[i32; 7], link: Option<&LinkContext<'_>>) {
        let mut next = self.base | self.marked;
        for (i, &n) in tags.iter().enumerate() {
            if n > 0 {
                next |= tag_bit(i);
            }
        }
        if next == self.style {
            return;
        }
        self.flush(link);
        self.style = next;
    }

    /// `emitImg`: where the scan resumes past an image (0: not one).
    fn emit_img(
        &mut self,
        found: Option<ImgFound>,
        cut: &mut [usize; 3],
        link: Option<&LinkContext<'_>>,
    ) -> usize {
        let Some(found) = found else { return 0 };
        if let Some(c) = found.cut {
            if c[0] >= cut[2] {
                *cut = c;
            }
        }
        if let Some(b) = found.boxed {
            self.flush(link);
            let l = self.cur_link(link);
            self.out.push(Piece {
                text: b.text.clone(),
                style: self.style,
                link: l,
                boxed: Some(Rc::new(b)),
            });
        } else if let Some(t) = found.text.filter(|t| !t.is_empty()) {
            self.text.push_str(&t);
        }
        found.next
    }
}

/// `inline`: one source line as styled pieces: the drawn HTML tags, inline links and images
/// and character references; emphasis in the `emphasis` and `markdown` modes; inline code,
/// Markdown links and images and backslash escapes in `markdown`. `md_link` is the link of the
/// Markdown link whose text this is.
fn inline(
    source: &str,
    base: u32,
    tags: &mut [i32; 7],
    mut env: Env<'_, '_>,
    md_link: Option<Rc<LabelLink>>,
) -> Vec<Piece> {
    let markdown = env.markup == Markup::Markdown;
    let emphasis = markdown || env.markup == Markup::Emphasis;
    let mut st = Line {
        source,
        base,
        out: Vec::new(),
        text: String::new(),
        style: base,
        marked: 0,
        md_link,
    };
    let mut marks = LineMarks::default();
    // A `data:` payload drawn as `…`, and the end of its `<img>` tag (#9282, D934).
    let mut cut = [0usize; 3];
    st.restyle(tags, env.link.as_deref());
    let b = source.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if i >= cut[0] && i < cut[1] {
            st.text.push('\u{2026}');
            i = cut[1];
            continue;
        }
        let ch = b[i];
        if let Some((formula, len)) = formula_at(source, i, env.formulas) {
            st.flush(env.link.as_deref());
            let link = st.cur_link(env.link.as_deref());
            st.out.push(Piece::formula(formula, st.style, link));
            i += len;
            continue;
        }
        let next = if ch == b'<' {
            scan_angle(&mut st, &mut env, tags, &mut marks, &mut cut, i)
        } else {
            scan_other(
                &mut st, &mut env, tags, &mut marks, &cut, i, ch, markdown, emphasis,
            )
        };
        if next > 0 {
            i = next;
        } else {
            let c = source[i..].chars().next().unwrap_or(' ');
            st.text.push(c);
            i += c.len_utf8();
        }
    }
    st.flush(env.link.as_deref());
    st.out
}

/// `scanTag || scanAnchorAt || emitImg(imgTagAt)` at a `<`.
fn scan_angle(
    st: &mut Line<'_>,
    env: &mut Env<'_, '_>,
    tags: &mut [i32; 7],
    marks: &mut LineMarks,
    cut: &mut [usize; 3],
    i: usize,
) -> usize {
    let source = st.source;
    if let Some((close, slot, len)) = formatting_tag_at(source, i) {
        if let Some(slot) = slot {
            tags[slot] = (tags[slot] + if close { -1 } else { 1 }).max(0);
        }
        st.restyle(tags, env.link.as_deref());
        return i + len;
    }
    if let Some(found) = scan_anchor_at(source, i, marks, env.link.as_deref()) {
        st.flush(env.link.as_deref());
        if let Some(ctx) = env.link.as_deref_mut() {
            return apply_anchor(source, i, found, ctx);
        }
    }
    let found = img_tag_at(source, i, marks, env.img.as_deref_mut());
    st.emit_img(found, cut, env.link.as_deref())
}

/// `scanBracket || scanPlain || scanMd` at any other character.
#[allow(clippy::too_many_arguments)]
fn scan_other(
    st: &mut Line<'_>,
    env: &mut Env<'_, '_>,
    tags: &mut [i32; 7],
    marks: &mut LineMarks,
    cut: &[usize; 3],
    i: usize,
    ch: u8,
    markdown: bool,
    emphasis: bool,
) -> usize {
    let source = st.source;
    let b = source.as_bytes();
    // scanBracket
    if markdown {
        if ch == b'!' && b.get(i + 1) == Some(&b'[') {
            let found = md_image_at(source, i, marks, env.img.as_deref_mut());
            let mut c = *cut;
            let next = st.emit_img(found, &mut c, env.link.as_deref());
            if next > 0 {
                return next;
            }
            st.text.push_str("![");
            return i + 2;
        }
        if ch == b'[' {
            if let Some((label, link, next)) =
                read_md_link(source, i, marks, env.link.as_deref_mut())
            {
                if !(i < cut[0] && next > cut[0]) {
                    st.flush(env.link.as_deref());
                    let mut child_tags = *tags;
                    let child = Env {
                        markup: env.markup,
                        formulas: env.formulas,
                        img: env.img.as_deref_mut(),
                        link: None,
                    };
                    let pieces = inline(&label, st.base | st.marked, &mut child_tags, child, link);
                    st.out.extend(pieces);
                    return next;
                }
            }
        }
    }
    // scanPlain
    if ch == b'&' {
        if let Some((v, len)) = entity_at(source, i, false) {
            st.text.push_str(&v);
            return i + len;
        }
        return 0;
    }
    if ch == b'\\' && markdown {
        if let Some(c) = source[i + 1..].chars().next().filter(|&c| is_escapable(c)) {
            st.text.push(c);
            return i + 1 + c.len_utf8();
        }
    }
    // scanMd
    if ch == b'`' {
        if !markdown {
            return 0;
        }
        let Some(p) = source[i + 1..].find('`') else {
            return 0;
        };
        let end = i + 1 + p;
        if p == 0 || (i < cut[0] && end > cut[0]) {
            return 0;
        }
        st.flush(env.link.as_deref());
        let l = st.cur_link(env.link.as_deref());
        // `pushSource`.
        let code = st.style | style::MONO;
        let mut from = i + 1;
        for at in i + 1..end {
            if let Some((formula, len)) = formula_at(source, at, env.formulas) {
                if at > from {
                    let text = source[from..at].to_string();
                    st.out.push(Piece::new(text, code, l.clone()));
                }
                st.out.push(Piece::formula(formula, code, l.clone()));
                from = at + len;
            }
        }
        if end > from {
            let text = source[from..end].to_string();
            st.out.push(Piece::new(text, code, l));
        }
        return end + 1;
    }
    if emphasis && (ch == b'*' || ch == b'_') {
        let len = emphasis_at(source, i, ch, st.marked);
        if len > 0 {
            st.marked ^= if len == 2 { style::BOLD } else { style::ITALIC };
            st.restyle(tags, env.link.as_deref());
            return i + len;
        }
    }
    0
}

/// `RE_ESCAPABLE`: the ASCII punctuation a backslash escapes in markdown.
fn is_escapable(c: char) -> bool {
    c.is_ascii_punctuation()
}

/// `tidy`: white space collapsed within and across pieces, the line trimmed; a box stays.
fn tidy(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::with_capacity(pieces.len());
    let mut space = true;
    for p in pieces {
        if p.boxed.is_some() {
            out.push(p);
            space = false;
            continue;
        }
        let mut text = collapsed(&p.text);
        if space && text.starts_with(' ') {
            text.remove(0);
        }
        if text.is_empty() {
            continue;
        }
        space = text.ends_with(' ');
        out.push(Piece::new(text, p.style, p.link));
    }
    if let Some(last) = out.last_mut().filter(|l| l.boxed.is_none()) {
        if last.text.ends_with(' ') {
            last.text.pop();
        }
    }
    out.retain(|p| !p.text.is_empty());
    out
}

/// `split`: a part wider than the line, cut between glyphs; full lines go to `out` and the
/// rest is returned.
fn split(
    part: &str,
    st: u32,
    width: &dyn Fn(&str) -> f64,
    max: f64,
    out: &mut Vec<String>,
) -> String {
    let _ = st;
    let mut chunk = String::new();
    let mut chunk_width = 0.0;
    let mut prev_zwj = false;
    let mut i = 0;
    while i < part.len() {
        let end = glyph_end(part, i, part.len());
        let ch = &part[i..end];
        let w = width(ch);
        let joined = chunk.is_empty() || prev_zwj || w == 0.0 || js_trim(ch).is_empty();
        if !joined && chunk_width + w > max {
            out.push(std::mem::take(&mut chunk));
            chunk_width = 0.0;
        }
        chunk.push_str(ch);
        chunk_width += w;
        prev_zwj = ch.ends_with('\u{200d}');
        i = end;
    }
    chunk
}

/// `wrap`: greedy word wrap of a line's pieces.
fn wrap(pieces: Vec<Piece>, font: &FontKey, m: &Measurer, max: f64, keep: bool) -> Vec<Vec<Piece>> {
    let mut out: Vec<Vec<Piece>> = Vec::new();
    let mut current: Vec<Piece> = Vec::new();
    let mut width = 0.0;
    for piece in pieces {
        if let Some(b) = &piece.boxed {
            if width > 0.0 && width + b.width > max {
                out.push(std::mem::take(&mut current));
                width = 0.0;
            }
            width += b.width;
            current.push(piece);
            continue;
        }
        let st = piece.style;
        let link = piece.link;
        let measure = |t: &str| m.width(t, font, st);
        let small = |t: &str| {
            if t.is_empty() {
                0.0
            } else {
                m.width(t, font, st)
            }
        };
        let raw_parts = pieces_of(&piece.text);
        let parts = line_breaks(&raw_parts);
        for p in 0..parts.len() {
            let mut part = parts[p].to_string();
            let core = js_trim(&part);
            let mut lead_len = part.len();
            let mut core_width = 0.0;
            let mut trail = 0.0;
            if !core.is_empty() {
                lead_len -= part.trim_start_matches(is_js_space).len();
                core_width = measure(core);
                trail = small(&part[lead_len + core.len()..]);
            }
            let mut lead = small(&part[..lead_len]);
            let fits = if part.ends_with('\u{ad}') {
                shy_fits(&parts, p, width, max, &measure)
            } else {
                width + lead + core_width <= max
            };
            if !fits && width > 0.0 {
                out.push(std::mem::take(&mut current));
                width = 0.0;
                part = part[lead_len..].to_string();
                lead = 0.0;
            }
            if !keep && width == 0.0 && lead + core_width > max {
                let mut full = Vec::new();
                part = split(&part, st, &small, max, &mut full);
                for chunk in full {
                    out.push(vec![Piece::new(chunk, st, link.clone())]);
                }
                width += measure(&part);
            } else {
                width += lead + core_width + trail;
            }
            current.push(Piece::new(part, st, link.clone()));
        }
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}

fn pieces_of(text: &str) -> Vec<&str> {
    pieces(text)
}

/// `shyFits`: a part that ends in a soft hyphen fits with its `-`, or with the parts it joins.
fn shy_fits(parts: &[&str], p: usize, width: f64, max: f64, measure: &dyn Fn(&str) -> f64) -> bool {
    let mut k = p;
    while k + 1 < parts.len() && parts[k].ends_with('\u{ad}') {
        k += 1;
    }
    let joined: String = parts[p..=k].concat();
    let rest: String = joined
        .trim_end_matches(is_js_space)
        .chars()
        .filter(|&c| c != '\u{ad}')
        .collect();
    let part = parts[p];
    let hyphened = format!("{}-", &part[..part.len() - '\u{ad}'.len_utf8()]);
    width + measure(&hyphened) <= max || width + measure(&rest) <= max
}

/// `finish`: neighbours of one style and link merged, the ends trimmed, soft hyphens resolved,
/// runs measured; a box is a run of its own.
fn finish(line: Vec<Piece>, broken: bool, font: &FontKey, m: &Measurer) -> Vec<Run> {
    let mut merged: Vec<Piece> = Vec::with_capacity(line.len());
    for p in line {
        match merged.last_mut() {
            Some(last)
                if last.boxed.is_none()
                    && p.boxed.is_none()
                    && last.style == p.style
                    && same_link(&last.link, &p.link) =>
            {
                last.text.push_str(&p.text)
            }
            _ => merged.push(p),
        }
    }
    if let Some(first) = merged.first_mut().filter(|p| p.boxed.is_none()) {
        first.text = first.text.trim_start_matches(is_js_space).to_string();
    }
    if let Some(last) = merged.last_mut().filter(|p| p.boxed.is_none()) {
        last.text = last.text.trim_end_matches(is_js_space).to_string();
        if broken && last.text.ends_with('\u{ad}') {
            last.text.pop();
            last.text.push('-');
        }
    }
    let mut runs = Vec::with_capacity(merged.len());
    let mut shift = 0.0;
    for p in merged {
        if let Some(b) = p.boxed {
            runs.push(Run {
                text: b.text.clone(),
                style: p.style,
                width: b.width,
                mono: false,
                font_size: None,
                dy: None,
                link: p.link,
                boxed: Some(b),
            });
            shift = 0.0;
            continue;
        }
        let text: String = p.text.chars().filter(|&c| c != '\u{ad}').collect();
        if text.is_empty() {
            continue;
        }
        let w = m.width(&text, font, p.style);
        let mut r = run(text, p.style, w, font.size, shift);
        r.link = p.link;
        runs.push(r);
        shift = shift_of(p.style);
    }
    runs
}

/// `layoutLiteralLine`: one written line laid out as it is, with no markup, wrapped at
/// `max_width`.
pub(crate) fn layout_literal_line(
    text: &str,
    font: &FontKey,
    max_width: f64,
    m: &Measurer,
    style: u32,
) -> MeasuredLabel {
    let wrapped = wrap(
        vec![Piece::new(text.to_string(), style, None)],
        font,
        m,
        max_width,
        false,
    );
    let last = wrapped.len().saturating_sub(1);
    let lines: Vec<Vec<Run>> = wrapped
        .into_iter()
        .enumerate()
        .map(|(i, line)| finish(line, i < last, font, m))
        .collect();
    let widths = lines
        .iter()
        .map(|line| line.iter().map(|r| r.width).sum())
        .collect();
    measured(
        lines.clone(),
        vec![0.0; lines.len()],
        widths,
        m,
        font,
        false,
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v13::core::text::measurer::DEFAULT_FONT_FAMILY;

    fn font() -> FontKey {
        FontKey {
            family: DEFAULT_FONT_FAMILY.into(),
            size: 16.0,
            weight: 400.0,
        }
    }

    #[test]
    fn lays_out_plain_and_formatted_labels() {
        let m = Measurer::new();
        let l = layout_label(
            "Hello world",
            &font(),
            f64::INFINITY,
            &m,
            LabelOptions::default(),
        );
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.lines[0][0].text, "Hello world");
        let l = layout_label(
            "a<br>b <b>c</b>",
            &font(),
            f64::INFINITY,
            &m,
            LabelOptions::default(),
        );
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[1].len(), 2);
        assert_eq!(l.lines[1][1].style, style::BOLD);
        let l = layout_label("one two three", &font(), 40.0, &m, LabelOptions::default());
        assert_eq!(l.lines.len(), 3);
    }
}
