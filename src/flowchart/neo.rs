//! Mermaid 12's default rendering: the `neo` look with the `redux-color`
//! theme, laid out the way Mermaid's ELK integration does it.
//!
//! Sizes follow Mermaid's shape code (`rendering-elements/shapes`) and its
//! HTML labels: 14px Arial (the browser fallback for `"Recursive Variable"`),
//! a line height of 21px, labels wrapped at 120px in nodes and 200px on links,
//! and a 120px minimum label width. The SVG has the same structure, classes,
//! CSS, markers and filters as Mermaid's. The layout itself is not ELK: it is
//! the crate's layered engine run with ELK's spacing, with orthogonal links,
//! ports spread along node sides and rounded corners, as ELK draws them.

use super::{Arrow, EdgeEnd, Flowchart, LabelType, Node, NodeShape, Stroke};
use crate::browser_math::BrowserMath;
use crate::c4::label::Rect32;
use crate::elk::{
    self, base64, basis_path, dist, js, points_json, pull, rounded_length, rounded_path, End,
    GCluster, GEdge, GNode, Geometry, Graph, Rect, Spacing,
};
use crate::layout::Point;
use crate::options::RenderOptions;
use crate::rough::RectF;
use crate::svg::{css_color, esc, safe_css_value};
use crate::text::svg_label::{self, Word};
use crate::text::{layout_units, FontStyle};
use std::fmt::Write;

pub(crate) const FONT_SIZE: f64 = 14.0;
/// `flowchart.wrappingWidth` for node labels in the neo look, also their
/// minimum width (`flowchart.minNodeWidth`).
pub(crate) const NODE_WRAP: f64 = 120.0;
/// Maximum width of a link label.
pub(crate) const EDGE_WRAP: f64 = 200.0;
/// `flowchart.padding`.
pub(crate) const NODE_PADDING: f64 = 15.0;
/// ELK's padding around the graph.
pub(crate) const MARGIN: f64 = 12.0;
/// Mermaid's padding around the drawing in the `viewBox`.
pub(crate) const VIEW_PADDING: f64 = 8.0;
pub(crate) const NODE_SPACING: f64 = 40.0;
pub(crate) const RANK_SPACING: f64 = 40.0;
pub(crate) const EDGE_SPACING: f64 = 20.0;
pub(crate) const CLUSTER_PADDING: f64 = 24.0;
/// Room for a cluster title, on top of its height.
pub(crate) const CLUSTER_TITLE_GAP: f64 = 3.0;
/// `themeVariables.radius` of the redux themes.
const RADIUS: f64 = 12.0;

pub(crate) const MARKERS: &str = include_str!("neo_markers.svg");

/// Cluster colors of `redux-color` (stroke, fill), picked by declaration order.
pub(crate) const CLUSTER_COLORS: usize = 12;

// ---------------------------------------------------------------------------
// Labels

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Seg {
    Text(String, FontStyle),
    /// Markup copied as is (already safe).
    Tag(String),
    Break,
}

/// A measured HTML label.
#[derive(Debug, Clone, Default)]
pub(crate) struct Label {
    pub(crate) html: String,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) wrapped: bool,
    pub(crate) markdown: bool,
    /// A markdown block Mermaid cannot render (a list item, a heading): its
    /// raw text, without a paragraph.
    pub(crate) raw_block: bool,
    /// With `htmlLabels: false`, the label as SVG text.
    pub(crate) svg: Option<SvgText>,
}

/// A label set as SVG `<text>` (`createText` with `useHtmlLabels` off).
#[derive(Debug, Clone, Default)]
pub(crate) struct SvgText {
    pub(crate) lines: Vec<Vec<Word>>,
    /// `getBBox()` of the `<text>`.
    pub(crate) bbox: Rect32,
}

/// Whether markdown text starts a block that `markdownToHTML` leaves as raw
/// text: a list item or a heading.
fn is_raw_block(text: &str) -> bool {
    let line = text.lines().next().unwrap_or_default();
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return false;
    }
    let t = &line[indent..];
    let ends_marker = |rest: &str| rest.is_empty() || rest.starts_with([' ', '\t']);
    if let Some(rest) = t.strip_prefix(['-', '*', '+']) {
        return ends_marker(rest);
    }
    let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if (1..=9).contains(&digits) {
        if let Some(rest) = t[digits..].strip_prefix(['.', ')']) {
            return ends_marker(rest);
        }
    }
    let hashes = t.len() - t.trim_start_matches('#').len();
    (1..=6).contains(&hashes) && ends_marker(&t[hashes..])
}

/// Inline tags kept in plain labels, as Mermaid's sanitizer does.
const INLINE_TAGS: &[&str] = &[
    "b", "strong", "i", "em", "u", "s", "del", "ins", "sub", "sup", "small", "mark", "code", "span",
];

fn tag_style(stack: &[&str]) -> FontStyle {
    let bold = stack.iter().any(|&t| t == "b" || t == "strong");
    let italic = stack.iter().any(|&t| t == "i" || t == "em");
    match (bold, italic) {
        (true, true) => FontStyle::BoldItalic,
        (true, false) => FontStyle::Bold,
        (false, true) => FontStyle::Italic,
        (false, false) => FontStyle::Regular,
    }
}

/// Splits `fa:fa-car` icons out of a text segment.
fn push_text(segs: &mut Vec<Seg>, text: &str, style: FontStyle) {
    let mut rest = text;
    while let Some(i) = find_icon(rest) {
        let (prefix_len, name_end) = i.1;
        if i.0 > 0 {
            segs.push(Seg::Text(rest[..i.0].to_string(), style));
        }
        let prefix = &rest[i.0..i.0 + prefix_len];
        let name = &rest[i.0 + prefix_len + 4..name_end];
        segs.push(Seg::Tag(format!(
            r#"<i class="{} fa-{}"></i>"#,
            esc(prefix),
            esc(name)
        )));
        rest = &rest[name_end..];
    }
    if !rest.is_empty() {
        segs.push(Seg::Text(rest.to_string(), style));
    }
}

/// Finds `fa[bklrs]?:fa-name`: (start, (prefix length, end of name)).
fn find_icon(s: &str) -> Option<(usize, (usize, usize))> {
    let bytes = s.as_bytes();
    let mut from = 0;
    while let Some(i) = s[from..].find("fa").map(|i| i + from) {
        let mut p = i + 2;
        if p < bytes.len() && b"bklrs".contains(&bytes[p]) && s[p + 1..].starts_with(":fa-") {
            p += 1;
        }
        if s[p..].starts_with(":fa-") {
            let start = p + 4;
            let end = start
                + s[start..]
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
                    .count();
            if end > start {
                return Some((i, (p - i, end)));
            }
        }
        from = i + 2;
    }
    None
}

fn parse_plain(text: &str) -> Vec<Seg> {
    let mut segs = Vec::new();
    let mut stack = Vec::new();
    let mut buf = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('\n') {
            push_text(&mut segs, &std::mem::take(&mut buf), tag_style(&stack));
            segs.push(Seg::Break);
            rest = after;
            continue;
        }
        if rest.starts_with('<') {
            if let Some(end) = rest.find('>') {
                let inner = rest[1..end].trim();
                let (closing, name) = match inner.strip_prefix('/') {
                    Some(n) => (true, n.trim()),
                    None => (false, inner),
                };
                if !closing && is_img_tag(name) {
                    // DOMPurify keeps an image and its allowed `src`;
                    // `configureLabelImages` styles it once laid out.
                    push_text(&mut segs, &std::mem::take(&mut buf), tag_style(&stack));
                    let src = img_src(name)
                        .filter(|u| crate::purify::uri_allowed(u))
                        .map(|u| format!(r#" src="{}""#, esc(&u)))
                        .unwrap_or_default();
                    segs.push(Seg::Tag(format!("<img{src}{IMG_STYLE}>")));
                    rest = &rest[end + 1..];
                    continue;
                }
                if let Some(&name) = INLINE_TAGS
                    .iter()
                    .find(|tag| tag.eq_ignore_ascii_case(name))
                {
                    push_text(&mut segs, &std::mem::take(&mut buf), tag_style(&stack));
                    if closing {
                        if let Some(i) = stack.iter().rposition(|&t| t == name) {
                            close_tags(&mut segs, stack.drain(i..).rev());
                        }
                    } else {
                        segs.push(Seg::Tag(format!("<{name}>")));
                        stack.push(name);
                    }
                    rest = &rest[end + 1..];
                    continue;
                }
            }
        }
        let c = rest.chars().next().expect("rest is not empty");
        buf.push(c);
        rest = &rest[c.len_utf8()..];
    }
    push_text(&mut segs, &buf, tag_style(&stack));
    close_tags(&mut segs, stack.into_iter().rev());
    segs
}

/// Where `configureLabelImages` puts an image's style.
const IMG_STYLE: &str = "\u{3}";

/// Whether a tag's inside (`img src='a.svg'`) opens an image.
fn is_img_tag(inner: &str) -> bool {
    let name = inner.split(|c: char| c.is_whitespace() || c == '/').next();
    name.is_some_and(|n| n.eq_ignore_ascii_case("img"))
}

/// The `src` attribute of an image tag's inside.
fn img_src(inner: &str) -> Option<String> {
    let lower = inner.to_ascii_lowercase();
    let mut from = 3;
    while let Some(i) = lower[from..].find("src").map(|i| i + from) {
        let before = lower[..i].chars().next_back();
        let after = lower[i + 3..].trim_start();
        if before.is_some_and(char::is_whitespace) {
            if let Some(value) = after.strip_prefix('=') {
                let value = value.trim_start();
                let offset = inner.len() - value.len();
                let raw = &inner[offset..];
                return Some(match raw.chars().next() {
                    Some(q @ ('"' | '\'')) => {
                        raw[1..].split(q).next().unwrap_or_default().to_string()
                    }
                    _ => raw
                        .split(|c: char| c.is_whitespace() || c == '/')
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                });
            }
        }
        from = i + 3;
    }
    None
}

/// `configureLabelImages`: an image-only label shows its (broken) images
/// at five times the font size; beside text they take the full width. The
/// oracle loads no image: Chromium draws a broken one 16px high alone,
/// 20px high at full width, and an image without `src` as nothing.
fn image_label(segs: &[Seg], html: String, min_width: f64, markdown: bool) -> Label {
    let has_text = segs
        .iter()
        .any(|s| matches!(s, Seg::Text(t, _) if !t.trim().is_empty()));
    let style = if has_text {
        r#" style="display: flex; flex-direction: column; width: 100%;""#.to_string()
    } else {
        // The default `fontSize` (16) times five.
        let w = js(16.0 * 5.0);
        format!(
            r#" style="display: flex; flex-direction: column; min-width: {w}px; max-width: {w}px;""#
        )
    };
    let html = html.replace(IMG_STYLE, &style);
    // Block images split the text into lines of their own.
    let (mut height, mut width) = (0.0, 0.0f64);
    let mut line: Vec<(String, FontStyle)> = Vec::new();
    let close = |line: &mut Vec<(String, FontStyle)>, height: &mut f64, width: &mut f64| {
        let runs = collapse_spaces(line);
        if runs.iter().any(|(t, _)| !t.is_empty()) {
            *height += line_height();
            let w: f64 = runs
                .iter()
                .map(|(t, s)| layout_units(arial_width(t, font_size(), *s)))
                .sum();
            *width = width.max(w);
        }
        line.clear();
    };
    for seg in segs {
        match seg {
            Seg::Tag(t) if t.starts_with("<img") => {
                close(&mut line, &mut height, &mut width);
                if t.contains(" src=") {
                    height += if has_text { 20.0 } else { 16.0 };
                }
            }
            Seg::Text(t, style) => line.push((t.clone(), *style)),
            Seg::Break => close(&mut line, &mut height, &mut width),
            Seg::Tag(_) => {}
        }
    }
    close(&mut line, &mut height, &mut width);
    Label {
        html,
        width: width.max(min_width),
        height,
        wrapped: false,
        markdown,
        raw_block: false,
        svg: None,
    }
}

fn close_tags<'a>(segs: &mut Vec<Seg>, tags: impl Iterator<Item = &'a str>) {
    for tag in tags {
        segs.push(Seg::Tag(format!("</{tag}>")));
    }
}

/// `**bold**`, `__bold__`, `*italic*` and `_italic_`, as Mermaid's markdown
/// labels support them.
pub(crate) fn parse_markdown(text: &str) -> Vec<Seg> {
    let mut segs = Vec::new();
    let mut stack = Vec::new();
    let mut buf = String::new();
    let chars: Vec<char> = text.chars().collect();
    // Check flanking once per run and remember the last possible single and
    // double closer for each delimiter so lookahead never rescans the label.
    let mut flanking = vec![(false, false); chars.len()];
    let mut last_closers = [[None; 2]; 2];
    let mut start = 0;
    while start < chars.len() {
        let c = chars[start];
        if !matches!(c, '*' | '_') {
            start += 1;
            continue;
        }
        let end = start + chars[start..].iter().take_while(|&&ch| ch == c).count();
        let prev = start.checked_sub(1).map(|i| chars[i]);
        let next = chars.get(end).copied();
        let can_open = next.is_some_and(|ch| !ch.is_whitespace())
            && (c != '_' || !prev.is_some_and(char::is_alphanumeric));
        let can_close = prev.is_some_and(|ch| !ch.is_whitespace())
            && (c != '_' || !next.is_some_and(char::is_alphanumeric));
        flanking[start..end].fill((can_open, can_close));
        if can_close {
            let last = &mut last_closers[usize::from(c == '_')];
            last[0] = Some(end - 1);
            if end - start >= 2 {
                last[1] = Some(end - 2);
            }
        }
        start = end;
    }
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            push_text(&mut segs, &std::mem::take(&mut buf), tag_style(&stack));
            segs.push(Seg::Break);
            i += 1;
            continue;
        }
        if c == '*' || c == '_' {
            let (can_open, can_close) = flanking[i];
            let last = last_closers[usize::from(c == '_')];
            let closes = |size: usize| last[size - 1].is_some_and(|position| position >= i + size);
            let single_close = stack.last() == Some(&"em")
                && (chars.get(i + 1) != Some(&c) || chars.get(i + 2) == Some(&c));
            let (tag, size) = if !single_close
                && chars.get(i + 1) == Some(&c)
                && (stack.contains(&"strong") || closes(2))
            {
                ("strong", 2)
            } else {
                ("em", 1)
            };
            // A delimiter that cannot close an open tag may still open a
            // nested one, as in `_a _b_ c_`.
            let open = stack.iter().rposition(|&t| t == tag).filter(|_| can_close);
            let emphasis = open.is_some() || (can_open && closes(size));
            if emphasis {
                push_text(&mut segs, &std::mem::take(&mut buf), tag_style(&stack));
                if let Some(j) = open {
                    // Reopen overlapping styles so the XHTML stays nested.
                    close_tags(&mut segs, stack[j..].iter().rev().copied());
                    stack.remove(j);
                    for tag in &stack[j..] {
                        segs.push(Seg::Tag(format!("<{tag}>")));
                    }
                } else {
                    segs.push(Seg::Tag(format!("<{tag}>")));
                    stack.push(tag);
                }
                i += size;
                continue;
            }
        }
        buf.push(c);
        i += 1;
    }
    push_text(&mut segs, &buf, tag_style(&stack));
    close_tags(&mut segs, stack.into_iter().rev());
    segs
}

/// The theme values that size a chart, set for the duration of a render.
#[derive(Debug, Clone, Copy)]
struct Font {
    /// Whether the font resolves to Liberation Mono (`courier`, `monospace`).
    monospace: bool,
    /// The theme's `fontSize`, which HTML labels inherit.
    size: f64,
    /// The theme's `radius`, of rounded rectangles.
    radius: f64,
    /// `markdownAutoWrap: false`: markdown text keeps its spaces as
    /// non-breaking ones.
    markdown_nowrap: bool,
}

thread_local! {
    static FONT: std::cell::Cell<Font> = const {
        std::cell::Cell::new(Font { monospace: false, size: FONT_SIZE, radius: RADIUS, markdown_nowrap: false })
    };
}

/// A positive number of pixels in a theme variable (`16px`, `5`).
fn theme_px(theme: &crate::theme::Theme, name: &str) -> Option<f64> {
    theme
        .s(name)
        .trim()
        .trim_end_matches("px")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}

/// Sets the chart's font and radius from its theme; returns the previous
/// ones.
fn set_font(theme: &crate::theme::Theme, config: &crate::config::DiagramConfig) -> Font {
    let font = Font {
        markdown_nowrap: config
            .raw
            .as_ref()
            .and_then(|r| r.get("markdownAutoWrap"))
            .and_then(crate::config::Value::as_bool)
            == Some(false),
        monospace: is_monospace(&theme.s("fontFamily")),
        size: theme_px(theme, "fontSize")
            .filter(|s| *s > 0.0)
            .unwrap_or(FONT_SIZE),
        radius: theme_px(theme, "radius").unwrap_or(RADIUS),
    };
    FONT.with(|f| f.replace(font))
}

/// Runs `f` with labels measured in `theme`'s font, as [`render`] does.
pub(crate) fn with_theme_font<R>(
    theme: &crate::theme::Theme,
    config: &crate::config::DiagramConfig,
    f: impl FnOnce() -> R,
) -> R {
    let previous = set_font(theme, config);
    let out = f();
    FONT.with(|f| f.set(previous));
    out
}

/// Corner radius of rounded rectangles.
fn radius() -> f64 {
    FONT.with(|f| f.get().radius)
}

/// Font size of HTML labels.
fn font_size() -> f64 {
    FONT.with(|f| f.get().size)
}

/// Height of a line of an HTML label (`line-height: 1.5`).
fn line_height() -> f64 {
    font_size() * 1.5
}

/// Every Liberation Mono glyph advances 1229/2048 em.
fn monospace_width(chars: usize, size: f64) -> f64 {
    chars as f64 * 1229.0 / 2048.0 * size
}

/// Advance width of `text` in the chart's font: Liberation Mono when the
/// theme's `fontFamily` starts with a monospace family, else Arial.
fn arial_width(text: &str, size: f64, style: FontStyle) -> f64 {
    if FONT.with(|f| f.get().monospace) {
        monospace_width(text.chars().count(), size)
    } else {
        crate::text::arial_width(text, size, style)
    }
}

/// A text node measured as it grows: [`Self::width`] is the [`arial_width`]
/// of the pieces pushed so far, without measuring them again.
struct TextRun {
    arial: crate::text::ArialRun,
    /// The number of characters, in a monospace font.
    chars: Option<usize>,
}

impl TextRun {
    fn new(style: FontStyle) -> Self {
        Self {
            arial: crate::text::ArialRun::new(style),
            chars: FONT.with(|f| f.get().monospace).then_some(0),
        }
    }

    fn push(&mut self, piece: &str) {
        match &mut self.chars {
            Some(n) => *n += piece.chars().count(),
            None => self.arial.push(piece),
        }
    }

    fn width(&self) -> f64 {
        match self.chars {
            Some(n) => monospace_width(n, font_size()),
            None => self.arial.width(font_size()),
        }
    }
}

/// Whether the first family of a CSS `font-family` list is one the
/// oracle's fontconfig maps to Liberation Mono.
fn is_monospace(families: &str) -> bool {
    let first = families.split(',').next().unwrap_or_default();
    let first = first.trim().trim_matches(['"', '\'']).to_ascii_lowercase();
    matches!(
        first.as_str(),
        "courier" | "courier new" | "monospace" | "liberation mono"
    )
}

/// Lays a label out like a `display: table` div with `max-width: wrap`:
/// on one line when it fits, else wrapped at spaces (`break-spaces`).
pub(crate) fn build_label(text: &str, ty: LabelType, wrap: f64, min_width: f64) -> Label {
    let markdown = ty == LabelType::Markdown;
    let raw_block = markdown && is_raw_block(text);
    let mut label = build_label_segs(text, markdown, raw_block, wrap, min_width);
    label.raw_block = raw_block;
    label
}

/// Closes a markdown paragraph and opens the next one.
const PARAGRAPH_BREAK: &str = "</p><p>";

fn build_label_segs(
    text: &str,
    markdown: bool,
    raw_block: bool,
    wrap: f64,
    min_width: f64,
) -> Label {
    let segs = if markdown && !raw_block {
        // `marked` splits blank-line separated paragraphs.
        let mut segs = Vec::new();
        for (i, paragraph) in text
            .split("\n\n")
            .filter(|p| !p.trim_matches('\n').is_empty())
            .enumerate()
        {
            if i > 0 {
                segs.push(Seg::Tag(PARAGRAPH_BREAK.to_string()));
            }
            segs.extend(parse_markdown(paragraph.trim_matches('\n')));
        }
        segs
    } else {
        parse_plain(text)
    };
    let mut html = String::new();
    // Lines of words; a word is a list of styled pieces.
    let mut lines: Vec<Vec<(String, FontStyle)>> = vec![Vec::new()];
    for seg in &segs {
        match seg {
            Seg::Text(t, style) if markdown && FONT.with(|f| f.get().markdown_nowrap) => {
                // `markdownToHTML` turns the spaces into `&nbsp;`.
                let mut escaped = String::new();
                crate::dom::escape_text(t, &mut escaped);
                html.push_str(&escaped.replace(' ', "&nbsp;"));
                lines
                    .last_mut()
                    .expect("at least one line")
                    .push((t.replace(' ', "\u{a0}"), *style));
            }
            Seg::Text(t, style) => {
                // Text nodes, serialized as HTML: quotes stay as they are.
                crate::dom::escape_text(t, &mut html);
                lines
                    .last_mut()
                    .expect("at least one line")
                    .push((t.clone(), *style));
            }
            Seg::Tag(t) if t == PARAGRAPH_BREAK => {
                html.push_str(t);
                lines.push(Vec::new());
            }
            Seg::Tag(t) => html.push_str(t),
            Seg::Break => {
                // As the browser serializes it.
                html.push_str("<br>");
                lines.push(Vec::new());
            }
        }
    }
    if html.contains(IMG_STYLE) {
        return image_label(&segs, html, min_width, markdown);
    }
    if text.trim().is_empty() && !text.contains('\n') {
        let empty = text.is_empty();
        return Label {
            html,
            width: 0.0,
            height: if empty { 0.0 } else { line_height() },
            wrapped: false,
            markdown,
            raw_block,
            svg: None,
        };
    }
    let run_width = |runs: &[(String, FontStyle)]| -> f64 {
        runs.iter()
            .map(|(t, s)| arial_width(t, font_size(), *s))
            .sum()
    };
    // On one line (`white-space: nowrap`), spaces collapse and those at the
    // ends of a line go away, even next to an empty icon.
    // Chromium rounds each text node up to its layout unit.
    let natural = lines
        .iter()
        .map(|l| {
            collapse_spaces(l)
                .iter()
                .map(|r| layout_units(run_width(std::slice::from_ref(r))))
                .sum::<f64>()
        })
        .fold(0.0, f64::max);
    if natural <= wrap {
        return Label {
            html,
            width: natural.max(min_width),
            height: lines.len() as f64 * line_height(),
            wrapped: false,
            markdown,
            raw_block,
            svg: None,
        };
    }
    // `white-space: break-spaces`: a line may break after any space, and
    // spaces keep their width, so each word carries the space after it. A
    // word wider than the box widens it; lines then fill the wider box.
    let lines: Vec<Vec<Piece>> = lines.iter().map(|line| break_pieces(line)).collect();
    let widest = lines.iter().flatten().fold(wrap, |m, p| m.max(p.width));
    let mut count = 0usize;
    for pieces in &lines {
        count += fill_rows(pieces, widest);
    }
    Label {
        html,
        width: widest.max(min_width),
        height: count as f64 * line_height(),
        wrapped: true,
        markdown,
        raw_block,
        svg: None,
    }
}

/// A piece of a `break-spaces` line that ends at a break opportunity.
#[derive(Debug, Clone, Copy)]
struct Piece {
    /// Its width on its text node's layout-unit grid.
    width: f64,
    /// The text node (counted per line) it ends in.
    run: usize,
    /// The grid width of its text in earlier nodes.
    lead: f64,
    /// Its start and end advance in the node it ends in, unrounded.
    start: f64,
    end: f64,
}

/// Splits a line's runs at their break opportunities. Chromium places a
/// text node's glyphs on its layout-unit grid, a piece spanning from its
/// rounded-up start to its rounded-up end; spaces opening the line are
/// measured apart, the rest of their node starting a grid of its own.
fn break_pieces(line: &[(String, FontStyle)]) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut open: Option<Piece> = None;
    let mut run = 0usize;
    let mut leading = true;
    for (t, s) in line {
        let mut t = t.as_str();
        if leading {
            let rest = t.trim_start_matches(' ');
            if rest.len() < t.len() {
                let end = arial_width(&t[..t.len() - rest.len()], font_size(), *s);
                if let Some(p) = open.take() {
                    pieces.push(p);
                }
                pieces.push(Piece {
                    width: layout_units(end),
                    run,
                    lead: 0.0,
                    start: 0.0,
                    end,
                });
                run += 1;
                t = rest;
            }
            leading = t.is_empty();
        }
        if t.is_empty() {
            continue;
        }
        // Each piece ends at the advance of the whole node up to it.
        let mut node = TextRun::new(*s);
        let mut start = 0.0;
        for (piece, broke) in split_breaks(t) {
            node.push(piece);
            if !broke {
                continue;
            }
            let stop = node.width();
            let width = layout_units(stop) - layout_units(start);
            let p = match open.take() {
                Some(p) => Piece {
                    width: p.width + width,
                    run,
                    lead: p.width,
                    start,
                    end: stop,
                },
                None => Piece {
                    width,
                    run,
                    lead: 0.0,
                    start,
                    end: stop,
                },
            };
            pieces.push(p);
            start = stop;
        }
        let stop = node.width();
        if layout_units(stop) > layout_units(start) {
            let width = layout_units(stop) - layout_units(start);
            open = Some(match open.take() {
                Some(p) => Piece {
                    width: p.width + width,
                    run,
                    lead: p.width,
                    start,
                    end: stop,
                },
                None => Piece {
                    width,
                    run,
                    lead: 0.0,
                    start,
                    end: stop,
                },
            });
        }
        run += 1;
    }
    pieces.extend(open);
    pieces
}

/// The number of rows `break-spaces` fills with `pieces` in a box `width`
/// wide. A line fits while its advance, unrounded within the text node it
/// ends in, overflows the box by at most a layout unit.
fn fill_rows(pieces: &[Piece], width: f64) -> usize {
    let mut rows = 1;
    // The line's start: its first piece, and the grid width of the line's
    // text before the node it now ends in.
    let mut first = 0usize;
    for (i, p) in pieces.iter().enumerate() {
        if i == first {
            continue;
        }
        let before: f64 = pieces[first..i]
            .iter()
            .filter(|q| q.run != p.run)
            .map(|q| q.width)
            .sum();
        let from = pieces[first..=i]
            .iter()
            .find(|q| q.run == p.run)
            .unwrap_or(p);
        if before + from.lead + (p.end - from.start) > width + 1.0 / 64.0 + 1e-9 {
            rows += 1;
            first = i;
        }
    }
    rows
}

/// Lays a label out as SVG text (`createText` with `useHtmlLabels` off),
/// wrapped at `wrap`. `middle` centers the lines on the origin; with
/// `background`, the size is the padded background's (link labels).
pub(crate) fn build_svg_label(
    text: &str,
    ty: LabelType,
    wrap: f64,
    middle: bool,
    background: bool,
) -> Label {
    let markdown = ty == LabelType::Markdown;
    let mono = FONT.with(|f| f.get().monospace);
    let (lines, bbox) = svg_label::layout(text, markdown, wrap, font_size(), mono, middle);
    let (width, height) = if background && !text.is_empty() {
        svg_label::background_size(&bbox)
    } else {
        (bbox.w, bbox.h)
    };
    Label {
        html: String::new(),
        width,
        height,
        wrapped: false,
        markdown,
        raw_block: false,
        svg: Some(SvgText { lines, bbox }),
    }
}

/// The `<g>` `createFormattedText` builds: the background rectangle and
/// the `<text>`. `rect` is the background's attributes after `style`.
pub(crate) fn svg_text_group(t: &SvgText, middle: bool, rect: &str, text_style: &str) -> String {
    svg_label::group(&t.lines, middle, rect, text_style, "")
}

/// The node label style `createText` puts on the `<text>`: strokes and
/// fills dropped, `color` renamed `fill`.
pub(crate) fn node_text_style(style: &str) -> String {
    let style = if style.contains("stroke:") {
        style.replacen("stroke:", "lineColor:", 1)
    } else {
        style.to_string()
    };
    let style = strip_decls(&style, "stroke:");
    let style = strip_decls(&style, "stroke-width:");
    let style = strip_decls(&style, "fill:");
    style.replace("color:", "fill:")
}

/// `s.replace(/<prefix>[^;]+;?/g, "")`.
fn strip_decls(s: &str, prefix: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(prefix) {
        let after = &rest[i + prefix.len()..];
        let n = after.find(';').unwrap_or(after.len());
        if n == 0 {
            out.push_str(&rest[..i + prefix.len()]);
            rest = after;
            continue;
        }
        out.push_str(&rest[..i]);
        rest = &after[n..];
        rest = rest.strip_prefix(';').unwrap_or(rest);
    }
    out.push_str(rest);
    out
}

/// Characters Chromium may break a line after, besides spaces: hyphens,
/// the question mark and the soft hyphen.
const BREAK_AFTER: [char; 4] = ['-', '?', '\u{2013}', '\u{ad}'];

/// Splits text after each space and each [`BREAK_AFTER`] character that
/// follows a non-space, and before an opening bracket that follows closing
/// punctuation.
/// Each piece comes with whether a line may break after it.
fn split_breaks(t: &str) -> impl Iterator<Item = (&str, bool)> {
    let mut rest = t;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut prev: Option<char> = None;
        let mut end = rest.len();
        let mut broke = false;
        for (i, c) in rest.char_indices() {
            // An opening bracket after closing punctuation starts a word.
            if i > 0
                && matches!(c, '(' | '[' | '{')
                && prev.is_some_and(|p| ".,;:!?)]}".contains(p))
            {
                (end, broke) = (i, true);
                break;
            }
            let after = i + c.len_utf8();
            if c == ' ' || (BREAK_AFTER.contains(&c) && prev.is_some_and(|p| p != ' ')) {
                (end, broke) = (after, true);
                break;
            }
            prev = Some(c);
        }
        let (piece, tail) = rest.split_at(end);
        rest = tail;
        Some((piece, broke))
    })
}

/// A line's runs with spaces collapsed and trimmed, as `white-space: nowrap`
/// lays them out.
fn collapse_spaces(line: &[(String, FontStyle)]) -> Vec<(String, FontStyle)> {
    let mut out: Vec<(String, FontStyle)> = Vec::new();
    // The run a collapsed space comes from.
    let mut pending: Option<usize> = None;
    let mut started = false;
    for (k, (t, s)) in line.iter().enumerate() {
        let mut buf = String::new();
        for c in t.chars() {
            if c == ' ' {
                if started && pending.is_none() {
                    pending = Some(k);
                }
                continue;
            }
            if let Some(from) = pending.take() {
                // The space stays in the text node it came from.
                match out.last_mut() {
                    Some(last) if from != k => last.0.push(' '),
                    _ => buf.push(' '),
                }
            }
            started = true;
            buf.push(c);
        }
        if !buf.is_empty() {
            out.push((buf, *s));
        }
    }
    out
}

pub(crate) fn label_div(
    label: &Label,
    wrap: Option<f64>,
    min_width: f64,
    class: &str,
    span_class: &str,
) -> String {
    label_div_styled(label, wrap, min_width, class, span_class, "")
}

/// A label's inline style as the CSSOM serializes it once set on an
/// element: `name: value !important;`, hex colors as `rgb()`.
fn cssom_style(style: &str) -> String {
    style
        .split(';')
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            let v = v.trim();
            let (v, important) = match v.strip_suffix("!important") {
                Some(v) => (v.trim(), " !important"),
                None => (v, ""),
            };
            let k = k.trim();
            // The CSSOM spells color keywords in lowercase.
            let v = if k == "color" && v.bytes().all(|b| b.is_ascii_alphabetic()) {
                v.to_ascii_lowercase()
            } else {
                css_color(v)
            };
            Some(format!("{k}: {v}{important};"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `label_div` with the node's `labelStyle`, which `createText` sets on
/// both the span and the div before the layout styles.
fn label_div_styled(
    label: &Label,
    wrap: Option<f64>,
    min_width: f64,
    class: &str,
    span_class: &str,
    label_style: &str,
) -> String {
    let mut style = cssom_style(label_style);
    if !style.is_empty() {
        style.push(' ');
    }
    style.push_str("display: ");
    style.push_str(if wrap.is_some() && (label.wrapped || min_width > 0.0) {
        "table"
    } else {
        "table-cell"
    });
    style.push_str("; white-space: ");
    style.push_str(if label.wrapped {
        "break-spaces"
    } else {
        "nowrap"
    });
    style.push_str("; line-height: 1.5;");
    if let Some(w) = wrap {
        let _ = write!(style, " max-width: {}px; text-align: center;", js(w));
        if label.wrapped {
            let _ = write!(style, " width: {}px;", js(w));
        } else if min_width > 0.0 {
            let _ = write!(style, " width: {}px;", js(min_width));
        }
    }
    let class_attr = if class.is_empty() {
        String::new()
    } else {
        format!(r#" class="{class}""#)
    };
    let span = if label.markdown {
        format!("{span_class} markdown-node-label")
    } else {
        span_class.to_string()
    };
    if label_style.is_empty() && label.html.trim().is_empty() && !label.markdown {
        // `nonMarkdownToHTML` of a blank label is empty.
        return format!(
            r#"<div xmlns="http://www.w3.org/1999/xhtml"{class_attr} style="{style}"><span class="{span}"></span></div>"#
        );
    }
    let content = if label.html.trim().is_empty() && !label.markdown {
        // `nonMarkdownToHTML` of a blank label is empty.
        String::new()
    } else if label.raw_block {
        label.html.clone()
    } else {
        format!("<p>{}</p>", label.html)
    };
    if label_style.is_empty() {
        return format!(
            r#"<div xmlns="http://www.w3.org/1999/xhtml"{class_attr} style="{style}"><span class="{span}">{content}</span></div>"#,
        );
    }
    format!(
        r#"<div style="{}" xmlns="http://www.w3.org/1999/xhtml"{class_attr}><span style="{}" class="{span}">{content}</span></div>"#,
        esc(&style),
        esc(label_style),
    )
}

// ---------------------------------------------------------------------------
// Styles

/// Mermaid's `styles2String`: label properties (`color`, `font-*`, `text-*`)
/// go to the label, the rest to the shape, each marked `!important`.
pub(crate) fn split_styles(props: &[(String, String)]) -> (String, String) {
    // `styles2Map`: a repeated property keeps its first place and its last
    // value.
    let mut map: Vec<(&str, &str)> = Vec::with_capacity(props.len());
    for (k, v) in props {
        let k = k.trim();
        match map.iter_mut().find(|(key, _)| *key == k) {
            Some(e) => e.1 = v,
            None => map.push((k, v)),
        }
    }
    let mut shape = Vec::new();
    let mut label = Vec::new();
    for (k, v) in map {
        if v.is_empty() {
            continue;
        }
        let Some(v) = safe_css_value(v) else { continue };
        if !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            continue;
        }
        let decl = format!("{k}:{v} !important");
        if k == "color" || k.starts_with("font") || k.starts_with("text") {
            label.push(decl);
        } else {
            shape.push(decl);
        }
    }
    (shape.join(";"), label.join(";"))
}

/// `styles2String(edge)`: the styles of the link's classes, then its own
/// styles, else the default ones.
fn edge_style_props(fc: &Flowchart, e: &super::Edge) -> Vec<(String, String)> {
    let mut props: Vec<(String, String)> = super::edge_class_styles(fc, e)
        .iter()
        .map(|d| {
            // `style.split(':')`: the key and the text up to a second `:`.
            let mut parts = d.split(':');
            let k = parts.next().unwrap_or_default().trim().to_string();
            let v = parts.next().unwrap_or_default().trim().to_string();
            (k, v)
        })
        .collect();
    props.extend(
        if e.styles.is_empty() {
            &fc.default_link_styles
        } else {
            &e.styles
        }
        .iter()
        .cloned(),
    );
    props
}

pub(crate) fn class_props<'a>(
    fc: &'a Flowchart,
    classes: &'a [String],
) -> impl Iterator<Item = &'a (String, String)> {
    let names = std::iter::once("default").chain(classes.iter().map(String::as_str));
    names
        .filter_map(move |name| fc.class_defs.iter().find(|c| c.name == name))
        .flat_map(|c| c.styles.iter())
}

pub(crate) fn class_css(fc: &Flowchart, id: &str) -> String {
    // `idSelector`: the id as `CSS.escape` writes it.
    let id = &crate::css::id_selector(id)[1..];
    let html = html_labels(fc);
    let mut out = String::new();
    for def in &fc.class_defs {
        if !def
            .name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        {
            continue;
        }
        let safe: Vec<(&str, &str)> = def
            .styles
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .filter_map(|(k, v)| safe_css_value(v).map(|v| (k.as_str(), v)))
            .filter(|(k, _)| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            .collect();
        let decls: String = safe
            .iter()
            .map(|(k, v)| {
                if *k == "stroke-dasharray" {
                    // The CSSOM lists the dashes with commas.
                    let dashes: Vec<&str> = v
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .filter(|d| !d.is_empty())
                        .collect();
                    format!("{k}:{}!important;", dashes.join(","))
                } else {
                    format!("{k}:{}!important;", css_color(v))
                }
            })
            .collect();
        if decls.is_empty() {
            continue;
        }
        let elements: &[&str] = if html {
            &["&gt;*", " span"]
        } else {
            &[" rect", " polygon", " ellipse", " circle", " path"]
        };
        for el in elements {
            let _ = write!(out, "#{id} .{}{el}{{{decls}}}", def.name);
        }
        // `textStyles`: the declarations mentioning `color`, with the first
        // `fill` renamed `bgFill` and then the first `color` renamed `fill`.
        let text: String = safe
            .iter()
            .map(|(k, v)| format!("{k}:{v}"))
            .filter(|s| s.contains("color"))
            .filter_map(|s| {
                let s = s.replacen("fill", "bgFill", 1).replacen("color", "fill", 1);
                let (k, v) = s.split_once(':')?;
                Some(format!("{}:{}!important;", k.trim(), css_color(v.trim())))
            })
            .collect();
        if !text.is_empty() {
            let _ = write!(out, "#{id} .{} tspan{{{text}}}", def.name);
        }
    }
    out
}

/// Mermaid's `evaluate`: false for `false`, `null` and `0`.
fn evaluate(v: &crate::config::Value) -> bool {
    use crate::config::Value;
    match v {
        Value::Bool(b) => *b,
        Value::Null => false,
        Value::Num(n) => *n != 0.0,
        Value::Str(s) => !matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "false" | "null" | "0"
        ),
        _ => true,
    }
}

/// Whether node labels are HTML: `labelHelper` reads only the top-level
/// `htmlLabels`.
pub(crate) fn node_html_labels(fc: &Flowchart) -> bool {
    fc.config
        .raw
        .as_ref()
        .and_then(|r| r.get("htmlLabels"))
        .is_none_or(evaluate)
}

/// `getEffectiveHtmlLabels`: `htmlLabels`, then `flowchart.htmlLabels`,
/// true by default.
pub(crate) fn html_labels(fc: &Flowchart) -> bool {
    let raw = fc.config.raw.as_ref();
    raw.and_then(|r| r.get("htmlLabels"))
        .or_else(|| raw.and_then(|r| r.path("flowchart.htmlLabels")))
        .and_then(crate::config::Value::as_bool)
        .unwrap_or(true)
}

// ---------------------------------------------------------------------------
// Shapes

/// A node drawn around its label.
pub(crate) struct Shape {
    pub(crate) w: f64,
    pub(crate) h: f64,
    /// SVG of the outline, centered on the node.
    pub(crate) svg: String,
    /// Offset of the label center from the node center.
    pub(crate) label_dx: f64,
    pub(crate) label_dy: f64,
    /// Hand-drawn look: the outline's `getBBox`, relative to the center.
    pub(crate) bbox: Option<(f64, f64, f64, f64)>,
    /// Hand-drawn look: the size the outline is drawn at.
    pub(crate) draw: Option<(f64, f64)>,
    /// A rough.js outline of the neo look (`roughness: 0`): the size its
    /// points are drawn at, which `w` and `h` (its `getBBox`) round off.
    pub(crate) rough_at: Option<(f64, f64)>,
}

fn points_attr(points: &[(f64, f64)]) -> String {
    points
        .iter()
        .map(|(x, y)| format!("{},{}", js(*x), js(*y)))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn style_attr(style: &str) -> String {
    format!(r#" style="{}""#, esc(style))
}

fn polygon(points: &[(f64, f64)], w: f64, h: f64, style: &str) -> String {
    format!(
        r#"<polygon points="{}" class="label-container" transform="translate({},{})"{}></polygon>"#,
        points_attr(points),
        js(-w / 2.0),
        js(h / 2.0),
        if style.is_empty() {
            String::new()
        } else {
            style_attr(style)
        }
    )
}

fn outer_path(d: &str, transform: Option<String>, style: &str) -> String {
    let transform = transform
        .map(|t| format!(r#" transform="{t}""#))
        .unwrap_or_default();
    format!(
        r#"<g class="basic label-container outer-path"{transform}><path d="{d}"{}></path></g>"#,
        style_attr(style)
    )
}

pub(crate) fn shape(kind: NodeShape, label: &Label, style: &str) -> Shape {
    let (lw, lh) = (label.width, label.height);
    let rect = |w: f64, h: f64, r: Option<f64>| {
        let radius = r
            .map(|r| format!(r#" rx="{0}" ry="{0}""#, js(r)))
            .unwrap_or_default();
        format!(
            r#"<rect class="basic label-container"{}{radius} x="{}" y="{}" width="{}" height="{}"></rect>"#,
            style_attr(style),
            js(-w / 2.0),
            js(-h / 2.0),
            js(w),
            js(h)
        )
    };
    let plain = |w: f64, h: f64, svg: String| Shape {
        w,
        h,
        svg,
        label_dx: 0.0,
        label_dy: 0.0,
        bbox: None,
        draw: None,
        rough_at: None,
    };
    match kind {
        NodeShape::Rounded => {
            let (w, h) = (lw + 2.0 * NODE_PADDING, lh + 2.0 * NODE_PADDING);
            plain(w, h, rect(w, h, Some(radius())))
        }
        NodeShape::Stadium => {
            let h = lh + 24.0;
            let inscribed = h * (std::f64::consts::PI / 98.0).browser_cos();
            let cap = (inscribed * inscribed - lh * lh).max(0.0).sqrt();
            let w = (lw + h / 4.0 + 40.0)
                .max(1.5 * h + (h - inscribed))
                .max(lw + 40.0 + h - cap);
            let r = h / 2.0;
            let (x0, x1) = (-w / 2.0 + r, w / 2.0 - r);
            let d = format!(
                "M{},{} L{},{} A{r},{r} 0 0 1 {},{} L{},{} A{r},{r} 0 0 1 {},{} Z",
                js(x0),
                js(-r),
                js(x1),
                js(-r),
                js(x1),
                js(r),
                js(x0),
                js(r),
                js(x0),
                js(-r),
                r = js(r)
            );
            plain(w, h, outer_path(&d, None, style))
        }
        NodeShape::Subroutine => {
            let total = lw + 16.0 + 28.0;
            let h = lh + 12.0;
            let w = total - 16.0;
            let pts = [
                (0.0, 0.0),
                (w, 0.0),
                (w, -h),
                (0.0, -h),
                (0.0, 0.0),
                (-8.0, 0.0),
                (w + 8.0, 0.0),
                (w + 8.0, -h),
                (-8.0, -h),
                (-8.0, 0.0),
            ];
            plain(total, h, polygon(&pts, w, h, style))
        }
        NodeShape::LinedCylinder => {
            // `linedCylinder.ts`: a cylinder with a line under its top.
            let w = lw + 32.0;
            let rx = w / 2.0;
            let ry = rx / (2.5 + w / 50.0);
            let h = lh + ry + 48.0;
            let d = format!(
                "M0,{ry} a{rx},{ry} 0,0,0 {w},0 a{rx},{ry} 0,0,0 {mw},0 l0,{h} a{rx},{ry} 0,0,0 {w},0 l0,{mh} M0,{line} a{rx},{ry} 0,0,0 {w},0",
                ry = js(ry),
                rx = js(rx),
                w = js(w),
                mw = js(-w),
                h = js(h),
                mh = js(-h),
                line = js(ry + h * 0.1),
            );
            let svg = format!(
                r#"<path d="{d}" class="basic label-container outer-path"{} transform="translate({}, {})"></path>"#,
                style_attr(style),
                js(-w / 2.0),
                js(-(h / 2.0 + ry))
            );
            // `getBBox` walks the relative path in single precision: the
            // bottom is the end of the side line plus the radius.
            let (ry32, h32) = (ry as f32, h as f32);
            let bottom = (ry32 + h32) + ry32;
            Shape {
                w,
                h: f64::from(bottom),
                svg,
                label_dx: 0.0,
                label_dy: ry,
                // The path's translation, in single precision.
                bbox: Some((
                    f64::from((-w / 2.0) as f32),
                    f64::from((-(h / 2.0 + ry)) as f32),
                    w,
                    f64::from(bottom),
                )),
                draw: None,
                rough_at: None,
            }
        }
        NodeShape::HorizontalCylinder => {
            // `tiltedCylinder.ts`: a cylinder on its side.
            let h = lh + 12.0;
            let ry = h / 2.0;
            let rx = ry / (2.5 + h / 50.0);
            let w = lw + rx + 12.0;
            let d = format!(
                "M0,0\n    a{rx},{ry} 0,0,1 0,{mh}\n    l{w},0\n    a{rx},{ry} 0,0,1 0,{h}\n    M{w},{mh}\n    a{rx},{ry} 0,0,0 0,{h}\n    l{mw},0",
                rx = js(rx),
                ry = js(ry),
                h = js(h),
                mh = js(-h),
                w = js(w),
                mw = js(-w),
            );
            let svg = format!(
                r#"<path d="{d}" class="basic label-container outer-path"{} transform="translate({}, {} )"></path>"#,
                style_attr(style),
                js(-w / 2.0),
                js(h / 2.0)
            );
            Shape {
                w: f64::from((w + 2.0 * rx) as f32),
                h,
                svg,
                label_dx: -rx,
                label_dy: 0.0,
                bbox: None,
                draw: None,
                rough_at: None,
            }
        }
        NodeShape::DataStore => {
            // `datastore.ts`: a rectangle dashed to show only its top and
            // bottom sides.
            let (w, h) = (lw + 4.0 * NODE_PADDING, lh + 2.0 * NODE_PADDING);
            let mut svg = rect(w, h, None);
            svg.insert_str(
                svg.len() - "></rect>".len(),
                &format!(r#" stroke-dasharray="{} {}""#, js(w), js(h)),
            );
            plain(w, h, svg)
        }
        NodeShape::Folder => {
            let p = folder_points(lw, lh);
            let total = p[4].1 * 2.0;
            let mut d = String::new();
            for (i, (x, y)) in p.iter().enumerate() {
                let _ = write!(
                    d,
                    "{}{},{} ",
                    if i == 0 { 'M' } else { 'L' },
                    js(*x),
                    js(*y)
                );
            }
            d.push('Z');
            let svg = format!(
                r#"<path d="{d}" class="basic label-container"{}></path>"#,
                style_attr(style)
            );
            let tab = ((lh + NODE_PADDING * 2.0) * 0.16).clamp(8.0, 14.0);
            Shape {
                w: p[3].0 * 2.0,
                h: f64::from(total as f32),
                svg,
                label_dx: 0.0,
                // The middle of the body, under the tab.
                label_dy: -total / 2.0 + tab + (total - tab) / 2.0,
                // `getBBox` of the path, in single precision.
                bbox: {
                    let b = |v: f64| super::path_length::blink_number(&js(v).to_string());
                    let (x0, y0, x1, y1) = (b(p[0].0), b(p[0].1), b(p[3].0), b(p[4].1));
                    Some((
                        f64::from(x0),
                        f64::from(y0),
                        f64::from(x1 - x0),
                        f64::from(y1 - y0),
                    ))
                },
                draw: None,
                rough_at: None,
            }
        }
        NodeShape::Cylinder => {
            let w = lw + 24.0;
            let rx = w / 2.0;
            let ry = rx / (2.5 + w / 50.0);
            let body = lh + 24.0 + ry;
            let d = format!(
                "M0,{ry} a{rx},{ry} 0,0,0 {w},0 a{rx},{ry} 0,0,0 {mw},0 l0,{body} a{rx},{ry} 0,0,0 {w},0 l0,{mbody}",
                ry = js(ry),
                rx = js(rx),
                w = js(w),
                mw = js(-w),
                body = js(body),
                mbody = js(-body)
            );
            let total = body + 2.0 * ry;
            let svg = format!(
                r#"<path d="{d}" class="basic label-container outer-path"{} transform="translate({}, {})"></path>"#,
                style_attr(style),
                js(-w / 2.0),
                js(-total / 2.0)
            );
            // `getBBox`: Chromium walks the relative path in `f32`, its
            // arcs as conics.
            Shape {
                w,
                h: f64::from(crate::mindmap::arcs::path_bbox(&d).h),
                svg,
                label_dx: 0.0,
                label_dy: NODE_PADDING / 1.5,
                bbox: None,
                draw: None,
                rough_at: None,
            }
        }
        NodeShape::Circle
        | NodeShape::SmallCircle
        | NodeShape::FilledCircle
        | NodeShape::FramedCircle => {
            let r = (lw * lw + lh * lh).sqrt() / 2.0 + 16.0;
            let svg = format!(
                r#"<circle class="basic label-container"{} r="{}" cx="0" cy="0"></circle>"#,
                style_attr(style),
                js(r)
            );
            // `getBBox()`: the radius as Chromium reads the attribute.
            let d = 2.0 * f64::from(crate::svg::css_length(r));
            plain(d, d, svg)
        }
        NodeShape::DoubleCircle => {
            let inner = (lw * lw + lh * lh).sqrt() / 2.0 + 16.0;
            let outer = inner + 12.0;
            let svg = format!(
                r#"<g class="basic label-container"{0}><circle class="outer-circle"{0} r="{1}" cx="0" cy="0"></circle><circle class="inner-circle"{0} r="{2}" cx="0" cy="0"></circle></g>"#,
                style_attr(style),
                js(outer),
                js(inner)
            );
            let d = 2.0 * f64::from(crate::svg::css_length(outer));
            plain(d, d, svg)
        }
        NodeShape::Ellipse => {
            let (w, h) = (lw + 2.0 * NODE_PADDING, lh + 2.0 * NODE_PADDING);
            let svg = format!(
                r#"<ellipse class="basic label-container"{} rx="{}" ry="{}" cx="0" cy="0"></ellipse>"#,
                style_attr(style),
                js(w / 2.0),
                js(h / 2.0)
            );
            plain(w, h, svg)
        }
        NodeShape::Diamond => {
            let s = lw + NODE_PADDING + lh + NODE_PADDING;
            let pts = [
                (s / 2.0, 0.0),
                (s, -s / 2.0),
                (s / 2.0, -s),
                (0.0, -s / 2.0),
            ];
            let svg = format!(
                r#"<polygon points="{}" class="label-container" transform="translate({}, {})"{}></polygon>"#,
                points_attr(&pts),
                js(-s / 2.0 + 0.5),
                js(s / 2.0),
                if style.is_empty() {
                    String::new()
                } else {
                    style_attr(style)
                }
            );
            plain(s, s, svg)
        }
        NodeShape::Hexagon => {
            let h = lh + 70.0;
            let m = h / 3.5;
            let w = lw + 2.0 * m + 32.0;
            let pts = [
                (m, 0.0),
                (w - m, 0.0),
                (w, -h / 2.0),
                (w - m, -h),
                (m, -h),
                (0.0, -h / 2.0),
            ];
            plain(w, h, polygon(&pts, w, h, style))
        }
        NodeShape::Odd => {
            let w = lw + 42.0;
            let h = lh + 24.0;
            let (x, y) = (-w / 2.0, -h / 2.0);
            let notch = y / 2.0;
            let pts = [(x + notch, y), (x, 0.0), (x + notch, -y), (-x, -y), (-x, y)];
            let mut d = String::new();
            for (i, (px, py)) in pts.iter().enumerate() {
                let _ = write!(
                    d,
                    "{}{},{} ",
                    if i == 0 { "M" } else { "L" },
                    js(*px),
                    js(*py)
                );
            }
            d.push('Z');
            let svg = outer_path(
                &d,
                Some(format!("translate({},0)", js(-notch / 2.0))),
                style,
            );
            Shape {
                w: w - notch,
                h,
                svg,
                label_dx: -notch / 2.0,
                label_dy: 0.0,
                bbox: None,
                draw: None,
                rough_at: None,
            }
        }
        NodeShape::LeanRight | NodeShape::LeanLeft | NodeShape::TrapezoidBottom => {
            let h = lh + NODE_PADDING;
            let w = lw + 2.0 * NODE_PADDING;
            let k = 3.0 * h / 6.0;
            let pts = match kind {
                NodeShape::LeanRight => [(-k, 0.0), (w, 0.0), (w + k, -h), (0.0, -h)],
                NodeShape::LeanLeft => [(0.0, 0.0), (w + k, 0.0), (w, -h), (-k, -h)],
                _ => [(-k, 0.0), (w + k, 0.0), (w, -h), (0.0, -h)],
            };
            plain(w + 2.0 * k, h, polygon(&pts, w, h, style))
        }
        NodeShape::TrapezoidTop => {
            let h = lh + 2.0 * NODE_PADDING;
            let w = lw + 4.0 * NODE_PADDING;
            let k = 3.0 * h / 6.0;
            let pts = [(0.0, 0.0), (w, 0.0), (w + k, -h), (-k, -h)];
            plain(w + 2.0 * k, h, polygon(&pts, w, h, style))
        }
        NodeShape::NotchedRect => {
            let (w, h) = (lw + 56.0, lh + 48.0);
            plain(w, h, polygon(&card_points(w, h), w, h, style))
        }
        NodeShape::LinedRect => {
            // `shadedProcess.ts`: drawn by `hand_drawn::neo_lined_rect`.
            let (w, h) = (lw + 2.0 * 16.0 + 8.0, lh + 2.0 * 12.0);
            Shape {
                label_dx: 4.0,
                ..plain(w, h, String::new())
            }
        }
        NodeShape::Choice => {
            let d = "M0 14 L14 0 L0 -14 L-14 0 L0 14";
            let svg = format!(
                r##"<g><path d="{d}" stroke="none" stroke-width="0" fill="#ffffff" style=""></path><path d="{d}" stroke="#000000" stroke-width="1.3" fill="none" stroke-dasharray="0 0" style=""></path></g>"##
            );
            plain(28.0, 28.0, svg)
        }
        NodeShape::Text => {
            let (w, h) = (lw + 2.0 * 16.0, lh + 2.0 * 12.0);
            let svg = format!(
                r#"<rect class="text"{} x="{}" y="{}" width="{}" height="{}"></rect>"#,
                style_attr(style),
                js(-w / 2.0),
                js(-h / 2.0),
                js(w),
                js(h)
            );
            plain(w, h, svg)
        }
        // Square corners: `A[text]` and the v12 shapes not drawn specially yet.
        _ => {
            let (w, h) = (lw + 2.0 * 16.0, lh + 2.0 * 12.0);
            plain(w, h, rect(w, h, None))
        }
    }
}

/// `stateStart.ts` and `stateEnd.ts` (`sm-circ` and `fr-circ`): fixed
/// circles with no label. `\u{1}` stands for the diagram id.
fn state_circle(kind: NodeShape, theme: &crate::theme::Theme) -> Shape {
    let shadow = if theme.get("nodeShadow").truthy() {
        " style=\"filter:url(#\u{1}-drop-shadow-small)\""
    } else {
        ""
    };
    if kind == NodeShape::SmallCircle {
        return Shape {
            w: 14.0,
            h: 14.0,
            svg: format!(
                r#"<circle class="state-start" r="7" width="14" height="14"{shadow}></circle>"#
            ),
            label_dx: 0.0,
            label_dy: 0.0,
            bbox: None,
            draw: None,
            rough_at: None,
        };
    }
    let (outer, inner) = (crate::state::emit::END_OUTER, crate::state::emit::END_INNER);
    let fill = theme.s("mainBkg");
    // The rough circle's `getBBox`, which reaches past its right edge.
    const W: f64 = 14.013_293_266_296_387;
    if kind == NodeShape::FilledCircle {
        let border = theme.s("nodeBorder");
        return Shape {
            w: W,
            h: 14.0,
            svg: format!(
                r#"<g><path d="{outer}" stroke="none" stroke-width="0" fill="{fill}" style="fill: {border} !important;"></path><path d="{outer}" stroke="{border}" stroke-width="1.3" fill="none" stroke-dasharray="0 0" style="fill: {border} !important;"></path></g>"#
            ),
            label_dx: 0.0,
            label_dy: 0.0,
            bbox: Some((-7.0, -7.0, W, 14.0)),
            draw: None,
            rough_at: None,
        };
    }
    let stroke = theme.s("lineColor");
    let inner_fill = {
        let v = theme.get("stateBorder");
        if v.truthy() {
            v.to_js_string()
        } else {
            theme.s("nodeBorder")
        }
    };
    Shape {
        w: W,
        h: 14.0,
        svg: format!(
            r#"<g class="outer-path"{shadow}><path d="{outer}" stroke="none" stroke-width="0" fill="{fill}" style=""></path><path d="{outer}" stroke="{stroke}" stroke-width="2" fill="none" stroke-dasharray="0 0" style=""></path><g><path d="{inner}" stroke="none" stroke-width="0" fill="{inner_fill}" style=""></path><path d="{inner}" stroke="{inner_fill}" stroke-width="2" fill="none" stroke-dasharray="0 0" style=""></path></g></g>"#
        ),
        label_dx: 0.0,
        label_dy: 0.0,
        bbox: Some((-7.0, -7.0, W, 14.0)),
        draw: None,
        rough_at: None,
    }
}

/// `anchor.ts`: a black dot of radius 1, drawn by rough.js with no
/// roughness, sized by its `getBBox`.
fn anchor(seed: i32, css_styles: &[String]) -> Shape {
    let mut o = crate::rough::Options::mermaid_classic(1.0, seed);
    o.stroke = false;
    let dot = crate::rough::circle(0.0, 0.0, 2.0, &o);
    let (bx, by, bw, bh) = dot.bbox().unwrap_or((-1.0, -1.0, 2.0, 2.0));
    let mut svg = format!(
        r#"<g class="anchor" style="{}">"#,
        esc(&css_styles.join(","))
    );
    for set in &dot.sets {
        let _ = write!(
            svg,
            r#"<path d="{}" stroke="none" stroke-width="0" fill="black"></path>"#,
            set.d()
        );
    }
    svg.push_str("</g>");
    Shape {
        w: bw,
        h: bh,
        svg,
        label_dx: 0.0,
        label_dy: 0.0,
        bbox: Some((bx, by, bw, bh)),
        draw: None,
        rough_at: None,
    }
}

/// The pixel `font-size` of a label style (`font-size:30px !important`).
fn label_font_size(label_style: &str) -> Option<f64> {
    label_style.split(';').find_map(|d| {
        let (k, v) = d.split_once(':')?;
        if k.trim() != "font-size" {
            return None;
        }
        let v = v.trim().trim_end_matches("!important").trim();
        v.strip_suffix("px")?.trim().parse().ok()
    })
}

/// Whether a node is drawn by `icon.ts`: an icon with no other `form`.
pub(crate) fn is_icon(n: &Node) -> bool {
    n.icon.is_some() && !matches!(n.form.as_deref(), Some("circle" | "square" | "rounded"))
}

/// The size of an icon (`Math.max(assetHeight, assetWidth)`).
fn icon_size(n: &Node) -> f64 {
    let (h, w) = (
        n.asset_height.unwrap_or(48.0),
        n.asset_width.unwrap_or(48.0),
    );
    if h.is_nan() || w.is_nan() {
        f64::NAN
    } else {
        h.max(w)
    }
}

/// `icon.ts`: the icon (no icon pack is registered, so Mermaid's unknown
/// icon) over or under its label, in an invisible box. The part drawn after
/// the label follows a `\u{4}`; the label offset is its top left corner.
fn icon_shape(n: &Node, label: &Label, color: &str, seed: i32) -> Shape {
    let size = icon_size(n);
    let top = n.pos.as_deref() == Some("t");
    let pad = if n.label.is_empty() { 0.0 } else { 8.0 };
    let (bw, bh) = (label.width, label.height);
    let (outer_w, outer_h) = (size.max(bw), size + bh + pad);
    let mut o = crate::rough::Options::mermaid_classic(1.0, seed);
    o.stroke = false;
    let rect_d = |x: f64, y: f64, w: f64, h: f64| {
        crate::rough::rectangle(x, y, w, h, &o)
            .sets
            .iter()
            .map(|s| s.d().to_string())
            .collect::<Vec<_>>()
    };
    let icon_y = if top {
        bh / 2.0 + pad / 2.0
    } else {
        -bh / 2.0 - pad / 2.0
    };
    let mut svg = format!(r#"<g transform="translate(0,{})">"#, js(icon_y));
    for d in rect_d(-size / 2.0, -size / 2.0, size, size) {
        let _ = write!(
            svg,
            r#"<path d="{d}" stroke="none" stroke-width="0" fill="none"></path>"#
        );
    }
    svg.push_str("</g>\u{4}<g>");
    for d in rect_d(-outer_w / 2.0, -outer_h / 2.0, outer_w, outer_h) {
        let _ = write!(
            svg,
            r#"<path d="{d}" stroke="none" stroke-width="0" fill="transparent"></path>"#
        );
    }
    let _ = write!(
        svg,
        r#"</g><g transform="translate({},{})" style="color: {};"><g><svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 80 80">{}</svg></g></g>"#,
        js(-size / 2.0),
        js(icon_y - size / 2.0),
        esc(color),
        js(size),
        js(size),
        crate::architecture::icons::UNKNOWN
    );
    let f = |v: f64| f64::from(v as f32);
    Shape {
        w: f(outer_w),
        h: f(outer_h),
        svg,
        label_dx: -bw / 2.0,
        label_dy: if top {
            -outer_h / 2.0
        } else {
            outer_h / 2.0 - bh
        },
        bbox: None,
        draw: None,
        rough_at: None,
    }
}

/// The outline `icon.ts` intersects links with: its box without a label,
/// else the icon and the label below or above it.
pub(crate) fn icon_outline(n: &Node, label: &Label, shape: &Shape) -> crate::elk::mermaid::Outline {
    use crate::elk::mermaid::{Outline, P};
    if n.label.is_empty() {
        return Outline::Rect;
    }
    let size = icon_size(n);
    let pad = 8.0;
    let (bw, bh, h) = (label.width, label.height, shape.h);
    let top = n.pos.as_deref() == Some("t");
    let pts: [(f64, f64); 8] = if top {
        [
            (-bw / 2.0, -h / 2.0),
            (bw / 2.0, -h / 2.0),
            (bw / 2.0, -h / 2.0 + bh + pad),
            (size / 2.0, -h / 2.0 + bh + pad),
            (size / 2.0, h / 2.0),
            (-size / 2.0, h / 2.0),
            (-size / 2.0, -h / 2.0 + bh + pad),
            (-bw / 2.0, -h / 2.0 + bh + pad),
        ]
    } else {
        [
            (-size / 2.0, -h / 2.0),
            (size / 2.0, -h / 2.0),
            (size / 2.0, -h / 2.0 + size),
            (bw / 2.0, -h / 2.0 + size),
            // Mermaid's `bbox.width / 2 / 2`.
            (bw / 2.0 / 2.0, h / 2.0),
            (-bw / 2.0, h / 2.0),
            (-bw / 2.0, -h / 2.0 + size),
            (-size / 2.0, -h / 2.0 + size),
        ]
    };
    Outline::Polygon(pts.iter().map(|&(x, y)| P::new(x, y)).collect())
}

/// `folder.ts`: a rectangle with a tab on its top left, around a label.
pub(crate) fn folder_points(lw: f64, lh: f64) -> [(f64, f64); 6] {
    let w = (lw + NODE_PADDING * 2.0).max(90.0);
    let content = lh + NODE_PADDING * 2.0;
    let tab = (content * 0.16).clamp(8.0, 14.0);
    let total = content + tab;
    let tab_w = (w * 0.38).max(28.0);
    let top = -total / 2.0;
    [
        (-w / 2.0, top),
        (-w / 2.0 + tab_w, top),
        (-w / 2.0 + tab_w, top + tab),
        (w / 2.0, top + tab),
        (w / 2.0, total / 2.0),
        (-w / 2.0, total / 2.0),
    ]
}

/// `card.ts`: a rectangle with its top left corner cut off.
pub(crate) fn card_points(w: f64, h: f64) -> [(f64, f64); 6] {
    const NOTCH: f64 = 12.0;
    [
        (NOTCH, -h),
        (w, -h),
        (w, 0.0),
        (0.0, 0.0),
        (0.0, -h + NOTCH),
        (NOTCH, -h),
    ]
}

/// Half the extent of a shape along one axis, at offset `d` on the other:
/// where a link leaving the node's box at that offset meets the outline.
/// `w` and `h` are the box size; `forward` tells the side (right or bottom).
fn half_extent(kind: NodeShape, w: f64, h: f64, vertical: bool, d: f64, forward: bool) -> f64 {
    let (along, across) = if vertical { (h, w) } else { (w, h) };
    if !vertical {
        // Slanted sides: `t` runs from 0 at the top to 1 at the bottom.
        let t = (d / h + 0.5).clamp(0.0, 1.0);
        let slant = match kind {
            NodeShape::LeanRight => Some(if forward { 1.0 - t } else { t }),
            NodeShape::LeanLeft => Some(if forward { t } else { 1.0 - t }),
            NodeShape::TrapezoidBottom => Some(t),
            NodeShape::TrapezoidTop => Some(1.0 - t),
            _ => None,
        };
        if let Some(f) = slant {
            // The box holds the polygon's full width: base plus two slants.
            let k = h / 2.0;
            return (w / 2.0 - k + k * f).clamp(0.0, w / 2.0);
        }
        if kind == NodeShape::Odd && !forward {
            let notch = h / 4.0;
            return (w / 2.0 - notch * (1.0 - (d.abs() / (h / 2.0)).min(1.0))).max(0.0);
        }
    }
    let d = d.abs();
    let full = along / 2.0;
    let v = match kind {
        NodeShape::Diamond => full * (1.0 - d / (across / 2.0)),
        NodeShape::Circle
        | NodeShape::DoubleCircle
        | NodeShape::SmallCircle
        | NodeShape::FilledCircle
        | NodeShape::FramedCircle => {
            let r = w / 2.0;
            (r * r - d * d).max(0.0).sqrt()
        }
        // `intersect.circle(node, 1, point)`.
        NodeShape::Anchor => (1.0 - d * d).max(0.0).sqrt(),
        NodeShape::Ellipse => full * (1.0 - (d / (across / 2.0)).powi(2)).max(0.0).sqrt(),
        NodeShape::Hexagon => {
            let m = h / 3.5;
            if vertical {
                if d <= w / 2.0 - m {
                    full
                } else {
                    full * (w / 2.0 - d) / m
                }
            } else {
                full - m * d / (h / 2.0)
            }
        }
        NodeShape::Stadium => {
            let r = h / 2.0;
            if vertical {
                let flat = w / 2.0 - r;
                if d <= flat {
                    full
                } else {
                    (r * r - (d - flat).powi(2)).max(0.0).sqrt()
                }
            } else {
                w / 2.0 - r + (r * r - d * d).max(0.0).sqrt()
            }
        }
        NodeShape::Cylinder | NodeShape::LinedCylinder if vertical => {
            let rx = w / 2.0;
            let ry = rx / (2.5 + w / 50.0);
            full - ry + ry * (1.0 - (d / rx).powi(2)).max(0.0).sqrt()
        }
        _ => full,
    };
    v.clamp(0.0, full)
}

// ---------------------------------------------------------------------------
// Outlines

/// Mermaid's `intersectLine`: where segment `q1 q2` meets line `p1 p2`.
fn intersect_line(p1: Point, p2: Point, q1: Point, q2: Point) -> Option<Point> {
    let a1 = p2.y - p1.y;
    let b1 = p1.x - p2.x;
    let c1 = p2.x * p1.y - p1.x * p2.y;
    let r3 = a1 * q1.x + b1 * q1.y + c1;
    let r4 = a1 * q2.x + b1 * q2.y + c1;
    if r3 != 0.0 && r4 != 0.0 && r3 * r4 > 0.0 {
        return None;
    }
    let a2 = q2.y - q1.y;
    let b2 = q1.x - q2.x;
    let c2 = q2.x * q1.y - q1.x * q2.y;
    let r1 = a2 * p1.x + b2 * p1.y + c2;
    let r2 = a2 * p2.x + b2 * p2.y + c2;
    if r1.abs() < 1e-6 && r2.abs() < 1e-6 && r1 * r2 > 0.0 {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    Some(Point {
        x: (b1 * c2 - b2 * c1) / denom,
        y: (a2 * c1 - a1 * c2) / denom,
    })
}

/// Mermaid's `intersectPolygon` for a node centered on `c`.
fn intersect_polygon(c: Point, w: f64, h: f64, poly: &[(f64, f64)], point: Point) -> Point {
    let min_x = poly.iter().fold(f64::INFINITY, |m, p| m.min(p.0));
    let min_y = poly.iter().fold(f64::INFINITY, |m, p| m.min(p.1));
    let left = c.x - w / 2.0 - min_x;
    let top = c.y - h / 2.0 - min_y;
    let mut hits: Vec<Point> = Vec::new();
    for i in 0..poly.len() {
        let (p1, p2) = (poly[i], poly[(i + 1) % poly.len()]);
        if let Some(p) = intersect_line(
            c,
            point,
            Point {
                x: left + p1.0,
                y: top + p1.1,
            },
            Point {
                x: left + p2.0,
                y: top + p2.1,
            },
        ) {
            hits.push(p);
        }
    }
    let d = |p: &Point| {
        let (dx, dy) = (p.x - point.x, p.y - point.y);
        (dx * dx + dy * dy).sqrt()
    };
    hits.sort_by(|a, b| d(a).partial_cmp(&d(b)).unwrap_or(std::cmp::Ordering::Equal));
    hits.first().copied().unwrap_or(c)
}

/// Where the ray from the center of a node through `point` leaves its
/// outline, for the shapes Mermaid does not intersect as rectangles.
fn outline_intersect(kind: NodeShape, c: Point, w: f64, h: f64, point: Point) -> Option<Point> {
    match kind {
        NodeShape::Diamond => {
            let s = w;
            let poly = [
                (s / 2.0, 0.0),
                (s, -s / 2.0),
                (s / 2.0, -s),
                (0.0, -s / 2.0),
            ];
            Some(intersect_polygon(c, w, h, &poly, point))
        }
        NodeShape::Hexagon => {
            let m = h / 3.5;
            let poly = [
                (m, 0.0),
                (w - m, 0.0),
                (w, -h / 2.0),
                (w - m, -h),
                (m, -h),
                (0.0, -h / 2.0),
            ];
            Some(intersect_polygon(c, w, h, &poly, point))
        }
        NodeShape::NotchedRect => Some(intersect_polygon(c, w, h, &card_points(w, h), point)),
        NodeShape::Circle | NodeShape::DoubleCircle | NodeShape::Anchor => {
            // intersectEllipse with rx = ry = r.
            let r = if kind == NodeShape::Anchor {
                1.0
            } else {
                w / 2.0
            };
            let px = c.x - point.x;
            let py = c.y - point.y;
            let det = (r * r * py * py + r * r * px * px).sqrt();
            let mut dx = (r * r * px / det).abs();
            if point.x < c.x {
                dx = -dx;
            }
            let mut dy = (r * r * py / det).abs();
            if point.y < c.y {
                dy = -dy;
            }
            Some(Point {
                x: c.x + dx,
                y: c.y + dy,
            })
        }
        _ => None,
    }
}

/// Mermaid's `outlineAttachPoint`: walks from the node's center line toward
/// `port`, on the link's axis, onto the node outline (twenty bisections).
fn attach_point(kind: NodeShape, r: &Rect, port: Point, next: Point) -> Option<Point> {
    let c = r.center();
    let (w, h) = (r.w, r.h);
    outline_intersect(kind, c, w, h, c)?;
    let (dx, dy) = (next.x - port.x, next.y - port.y);
    if dx == 0.0 && dy == 0.0 || (dx.abs() > 1e-6 && dy.abs() > 1e-6) {
        return None;
    }
    let horizontal = dx.abs() > dy.abs();
    // ELK's port sits on the node's box.
    let port = if horizontal {
        Point {
            x: if port.x > c.x { r.x + w } else { r.x },
            y: port.y,
        }
    } else {
        Point {
            x: port.x,
            y: if port.y > c.y { r.y + h } else { r.y },
        }
    };
    let along = |t: f64| {
        if horizontal {
            Point { x: t, y: port.y }
        } else {
            Point { x: port.x, y: t }
        }
    };
    let inside = |p: Point| {
        let Some(x) = outline_intersect(kind, c, w, h, p) else {
            return false;
        };
        (p.x - c.x).hypot(p.y - c.y) <= (x.x - c.x).hypot(x.y - c.y) + 1e-9
    };
    let (mut inner, mut outer) = if horizontal {
        (c.x, port.x)
    } else {
        (c.y, port.y)
    };
    if !inside(along(inner)) {
        return None;
    }
    if inside(along(outer)) {
        return Some(port);
    }
    for _ in 0..20 {
        let mid = (inner + outer) / 2.0;
        if inside(along(mid)) {
            inner = mid;
        } else {
            outer = mid;
        }
    }
    Some(along(inner))
}

// ---------------------------------------------------------------------------
// Links

/// Space a marker takes at an end, for the dash array (`markerOffsets2`).
pub(crate) fn marker_gap(a: Arrow) -> f64 {
    match a {
        Arrow::None => 0.0,
        Arrow::Point => 4.0,
        Arrow::Circle | Arrow::Cross => 12.5,
    }
}

/// A copy of marker `name` with its paths, circles and lines stroked (and,
/// for filled arrows, filled) with `color`, as `addEdgeMarker` clones it.
fn colored_marker(id: &str, name: &str, new_name: &str, color: &str, filled: bool) -> String {
    let open = format!(r#"<marker id="ID_flowchart-v2-{name}""#);
    let Some(start) = MARKERS.find(&open) else {
        return String::new();
    };
    let end = MARKERS[start..]
        .find("</marker>")
        .map_or(MARKERS.len(), |i| start + i + "</marker>".len());
    let marker = &MARKERS[start..end];
    // Serialized attribute values come out trimmed.
    let color = esc(color.trim());
    // DOMPurify drops a value that reads as a URI scheme, such as the
    // `stroke:red` a hand-drawn link passes for its color.
    let attrs = if !crate::purify::uri_allowed(&color) {
        String::new()
    } else if filled {
        format!(r#" stroke="{color}" fill="{color}""#)
    } else {
        format!(r#" stroke="{color}""#)
    };
    let mut out = String::new();
    let mut rest = marker;
    while let Some(i) = rest.find('<') {
        let tag_end = rest[i..].find('>').map_or(rest.len(), |j| i + j);
        let tag = &rest[i..tag_end];
        out.push_str(&rest[..i]);
        out.push_str(tag);
        if ["<path ", "<circle ", "<line "]
            .iter()
            .any(|t| tag.starts_with(t))
        {
            out.push_str(&attrs);
        }
        rest = &rest[tag_end..];
        if let Some(r) = rest.strip_prefix('>') {
            out.push('>');
            rest = r;
        }
    }
    out.push_str(rest);
    out.replacen(
        &open,
        &format!(r#"<marker id="{id}_flowchart-v2-{new_name}""#),
        1,
    )
}

pub(crate) fn marker_name(a: Arrow, end: bool) -> Option<&'static str> {
    Some(match (a, end) {
        (Arrow::None, _) => return None,
        (Arrow::Point, true) => "pointEnd-margin",
        (Arrow::Point, false) => "pointStart-margin",
        (Arrow::Circle, true) => "circleEnd-margin",
        (Arrow::Circle, false) => "circleStart-margin",
        (Arrow::Cross, true) => "crossEnd-margin",
        (Arrow::Cross, false) => "crossStart-margin",
    })
}

// ---------------------------------------------------------------------------
// Rendering
pub(crate) fn render(fc: &Flowchart, o: &RenderOptions) -> String {
    let theme = crate::theme::Theme::resolve(&fc.config, "flowchart");
    with_theme_font(&theme, &fc.config, || render_svg(fc, o, &theme))
}

/// The measured parts of a flowchart: node styles, labels and shapes, link
/// labels and subgraph titles.
pub(crate) struct Measured {
    pub(crate) node_styles: Vec<(String, String)>,
    pub(crate) node_labels: Vec<Label>,
    pub(crate) shapes: Vec<Shape>,
    pub(crate) edge_labels: Vec<Option<Label>>,
    pub(crate) cluster_labels: Vec<Label>,
}

/// `flowchart.minNodeWidth`, the node labels' minimum width.
pub(crate) fn min_node_width(fc: &Flowchart) -> f64 {
    fc.config
        .lookup("flowchart", "minNodeWidth")
        .and_then(|v| v.as_f64())
        .unwrap_or(NODE_WRAP)
}

pub(crate) fn measure(fc: &Flowchart) -> Measured {
    let hd = super::hand_drawn::Hd::of(fc);
    // Nodes: label, outline and size.
    let node_styles: Vec<(String, String)> = fc
        .nodes
        .iter()
        .map(|n| split_styles(&super::hand_drawn::compiled_styles(fc, n)))
        .collect();
    let node_html = node_html_labels(fc);
    let html = html_labels(fc);
    let min_width = min_node_width(fc);
    let node_labels: Vec<Label> = fc
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if n.shape == NodeShape::Hourglass {
                // `hourglass.ts` empties the label.
                return if node_html {
                    let mut l = build_label("", n.label_type, NODE_WRAP, 0.0);
                    l.html.clear();
                    // Mermaid sets no text: no `<p>` either.
                    l.raw_block = true;
                    l
                } else {
                    build_svg_label("", n.label_type, NODE_WRAP, true, false)
                };
            }
            if !node_html {
                let round = matches!(n.shape, NodeShape::Circle | NodeShape::DoubleCircle);
                let mut l = build_svg_label(&n.label, n.label_type, NODE_WRAP, true, false);
                if !round && !n.label.is_empty() {
                    l.width = l.width.max(min_width);
                }
                return l;
            }
            if is_icon(n) && hd.is_none() {
                // The icon's label has no minimum width, and its paragraph
                // a 2px padding (`.icon-shape p`).
                let mut l = build_label(&n.label, n.label_type, NODE_WRAP, 0.0);
                if !n.label.is_empty() {
                    l.width += 4.0;
                    l.height += 4.0;
                }
                return l;
            }
            let round = matches!(n.shape, NodeShape::Circle | NodeShape::DoubleCircle);
            let min = if round || n.label.is_empty() {
                0.0
            } else {
                min_width
            };
            // A `font-size` label style sizes the label's text.
            let size = label_font_size(&node_styles[i].1);
            let previous = size.map(|size| {
                FONT.with(|f| {
                    let mut font = f.get();
                    let previous = font;
                    font.size = size;
                    f.set(font);
                    previous
                })
            });
            let l = build_label(&n.label, n.label_type, NODE_WRAP, min);
            if let Some(previous) = previous {
                FONT.with(|f| f.set(previous));
            }
            l
        })
        .collect();
    let mut neo_rough = None;
    let shapes: Vec<Shape> = fc
        .nodes
        .iter()
        .zip(&node_labels)
        .zip(&node_styles)
        .map(|((n, l), (s, _))| match &hd {
            Some(hd) => {
                let st = super::hand_drawn::NodeStyles::new(fc, n, s);
                super::hand_drawn::shape(n.shape, l, &st, hd)
            }
            None if n.shape == NodeShape::Stadium => {
                let st = super::hand_drawn::NodeStyles::new(fc, n, s);
                let any = neo_rough.get_or_insert_with(|| super::hand_drawn::Hd::any_look(fc));
                super::hand_drawn::neo_stadium(l, &st, any)
            }
            None if n.shape == NodeShape::Fork => {
                let st = super::hand_drawn::NodeStyles::new(fc, n, s);
                let any = neo_rough.get_or_insert_with(|| super::hand_drawn::Hd::any_look(fc));
                let theme = crate::theme::Theme::resolve(&fc.config, "flowchart");
                let vertical = matches!(
                    fc.direction,
                    super::Direction::LeftRight | super::Direction::RightLeft
                );
                super::hand_drawn::neo_fork(vertical, &st, any, &theme.s("lineColor"))
            }
            None if n.shape == NodeShape::Hourglass => {
                let st = super::hand_drawn::NodeStyles::new(fc, n, s);
                let any = neo_rough.get_or_insert_with(|| super::hand_drawn::Hd::any_look(fc));
                // `hourglass.ts`: a fixed 30 by 30 bow tie with no label.
                let pts = [(0.0, 0.0), (30.0, 0.0), (0.0, 30.0), (30.0, 30.0)];
                let d = super::hand_drawn::neo_points_path(&pts);
                Shape {
                    w: 30.0,
                    h: 30.0,
                    svg: super::hand_drawn::neo_path(
                        &d,
                        r#" class="basic label-container outer-path" transform="translate(-15, -15)""#,
                        &st,
                        any,
                        s,
                    ),
                    label_dx: 0.0,
                    label_dy: 0.0,
                    bbox: None,
                    draw: None,
                    rough_at: None,
                }
            }
            None if n.shape == NodeShape::WindowPane => {
                let st = super::hand_drawn::NodeStyles::new(fc, n, s);
                let any = neo_rough.get_or_insert_with(|| super::hand_drawn::Hd::any_look(fc));
                // `windowPane.ts`: a frame of `RO` on the top and left.
                const RO: f64 = 10.0;
                let (w, h) = (l.width + 32.0, l.height + 24.0);
                let (x, y) = (-w / 2.0, -h / 2.0);
                let d = format!(
                    "M{},{} L{},{} L{},{} L{},{} L{},{} M{},{} L{},{} M{},{} L{},{}",
                    js(x - RO),
                    js(y - RO),
                    js(x + w),
                    js(y - RO),
                    js(x + w),
                    js(y + h),
                    js(x - RO),
                    js(y + h),
                    js(x - RO),
                    js(y - RO),
                    js(x - RO),
                    js(y),
                    js(x + w),
                    js(y),
                    js(x),
                    js(y - RO),
                    js(x),
                    js(y + h),
                );
                Shape {
                    w: w + RO,
                    h: h + RO,
                    svg: super::hand_drawn::neo_path(
                        &d,
                        r#" transform="translate(5, 5)" class="basic label-container outer-path""#,
                        &st,
                        any,
                        s,
                    ),
                    label_dx: RO / 2.0,
                    label_dy: RO / 2.0,
                    bbox: None,
                    draw: None,
                    rough_at: None,
                }
            }
            None if n.shape == NodeShape::DividedRect => {
                let st = super::hand_drawn::NodeStyles::new(fc, n, s);
                let any = neo_rough.get_or_insert_with(|| super::hand_drawn::Hd::any_look(fc));
                // `dividedRect.ts`: a band of a fifth of the height on top.
                let padding = fc
                    .config
                    .lookup("flowchart", "padding")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(15.0);
                let (w, h) = (l.width + 16.0, l.height + 16.0);
                let ro = h * 0.2;
                let (x, y) = (-w / 2.0, -h / 2.0 - ro / 2.0);
                let pts = [
                    [x, y + ro],
                    [-x, y + ro],
                    [-x, -y],
                    [x, -y],
                    [x, y],
                    [-x, y],
                    [-x, y + ro],
                ];
                // `getBBox` measures in floats.
                let f = |v: f64| f64::from(v as f32);
                Shape {
                    w: f(w),
                    h: f(-y - y),
                    svg: super::hand_drawn::neo_polygon(
                        &pts,
                        r#" class="basic label-container outer-path""#,
                        &st,
                        any,
                        s,
                    ),
                    label_dx: x + padding / 2.0 + l.width / 2.0,
                    label_dy: y + ro + padding / 2.0 + l.height / 2.0,
                    bbox: None,
                    draw: None,
                    rough_at: None,
                }
            }
            None if matches!(n.shape, NodeShape::Triangle | NodeShape::FlippedTriangle) => {
                let st = super::hand_drawn::NodeStyles::new(fc, n, s);
                let any = neo_rough.get_or_insert_with(|| super::hand_drawn::Hd::any_look(fc));
                // `triangle.ts` and `flippedTriangle.ts`: as tall as wide.
                let padding = fc
                    .config
                    .lookup("flowchart", "padding")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(15.0);
                let h = l.width + 2.0 * padding + l.height;
                let flipped = n.shape == NodeShape::FlippedTriangle;
                let pts = if flipped {
                    [(0.0, -h), (h, -h), (h / 2.0, 0.0)]
                } else {
                    [(0.0, 0.0), (h, 0.0), (h / 2.0, -h)]
                };
                let d = super::hand_drawn::neo_points_path(&pts);
                let attrs = format!(
                    r#" transform="translate({}, {})" class="outer-path""#,
                    js(-h / 2.0),
                    js(h / 2.0)
                );
                let label_top = if flipped {
                    -h / 2.0 + padding / 2.0
                } else {
                    let p = if node_html { padding / 2.0 } else { padding };
                    h / 2.0 - (l.height + p)
                };
                Shape {
                    w: h,
                    h,
                    svg: super::hand_drawn::neo_path(&d, &attrs, &st, any, s),
                    label_dx: 0.0,
                    label_dy: label_top + l.height / 2.0,
                    bbox: None,
                    draw: None,
                    rough_at: None,
                }
            }
            None if n.shape == NodeShape::SlopedRect => {
                let st = super::hand_drawn::NodeStyles::new(fc, n, s);
                let any = neo_rough.get_or_insert_with(|| super::hand_drawn::Hd::any_look(fc));
                // `slopedRect.ts`: the top rises by half the height.
                let padding = fc
                    .config
                    .lookup("flowchart", "padding")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(15.0);
                let (w, h) = (l.width + 32.0, l.height + 24.0);
                let (x, y) = (-w / 2.0, -h / 2.0);
                let pts = [(x, y), (x, y + h), (x + w, y + h), (x + w, y - h / 2.0)];
                let d = super::hand_drawn::neo_points_path(&pts);
                let attrs = format!(
                    r#" class="basic label-container  outer-path" transform="translate(0, {})""#,
                    js(h / 4.0)
                );
                Shape {
                    w,
                    h: h * 1.5,
                    svg: super::hand_drawn::neo_path(&d, &attrs, &st, any, s),
                    label_dx: -w / 2.0 + padding + l.width / 2.0,
                    label_dy: -h / 4.0 + padding + l.height / 2.0,
                    bbox: None,
                    draw: None,
                    rough_at: None,
                }
            }
            None if n.shape == NodeShape::Bolt => {
                let st = super::hand_drawn::NodeStyles::new(fc, n, s);
                let any = neo_rough.get_or_insert_with(|| super::hand_drawn::Hd::any_look(fc));
                // `lightningBolt.ts`: a fixed bolt with no label.
                let (w, h, gap) = (35.0, 35.0, 7.0);
                let pts = [
                    (w, 0.0),
                    (0.0, h + gap / 2.0),
                    (w - 2.0 * gap, h + gap / 2.0),
                    (0.0, 2.0 * h),
                    (w, h - gap / 2.0),
                    (2.0 * gap, h - gap / 2.0),
                ];
                let d = super::hand_drawn::neo_points_path(&pts);
                let attrs = format!(
                    r#" class="outer-path" transform="translate(-{},{})""#,
                    js(w / 2.0),
                    js(-h)
                );
                Shape {
                    w,
                    h: 2.0 * h,
                    svg: super::hand_drawn::neo_path(&d, &attrs, &st, any, s),
                    label_dx: 0.0,
                    label_dy: 0.0,
                    bbox: None,
                    draw: None,
                    rough_at: None,
                }
            }
            None if n.shape == NodeShape::Anchor => anchor(fc.config.hand_drawn_seed(), &n.style_text),
            None if is_icon(n) => {
                let stroke = super::hand_drawn::compiled_styles(fc, n)
                    .into_iter()
                    .rev()
                    .find(|(k, _)| k == "stroke")
                    .map(|(_, v)| v);
                let color = stroke.unwrap_or_else(|| {
                    crate::theme::Theme::resolve(&fc.config, "flowchart").s("nodeBorder")
                });
                icon_shape(n, l, &color, fc.config.hand_drawn_seed())
            }
            None if n.shape == NodeShape::LinedRect => {
                let mut sh = shape(n.shape, l, s);
                let st = super::hand_drawn::NodeStyles::new(fc, n, s);
                let any = neo_rough.get_or_insert_with(|| super::hand_drawn::Hd::any_look(fc));
                sh.svg = super::hand_drawn::neo_lined_rect(sh.w, sh.h, &st, any, s);
                sh
            }
            None if matches!(n.shape, NodeShape::SmallCircle | NodeShape::FramedCircle)
                || (n.shape == NodeShape::FilledCircle && s.is_empty()) =>
            {
                let theme = crate::theme::Theme::resolve(&fc.config, "flowchart");
                state_circle(n.shape, &theme)
            }
            None if super::neo_shapes::handles(n.shape) => {
                let any = neo_rough.get_or_insert_with(|| super::hand_drawn::Hd::any_look(fc));
                let ctx = super::neo_shapes::Ctx {
                    paint: Some((super::hand_drawn::NodeStyles::new(fc, n, s), any, s)),
                    label: l,
                    padding: node_padding(fc),
                };
                match super::neo_shapes::shape(n.shape, &ctx) {
                    Some((sh, _)) => sh,
                    None => shape(n.shape, l, s),
                }
            }
            None => shape(n.shape, l, s),
        })
        .collect();
    let edge_labels: Vec<Option<Label>> = fc
        .edges
        .iter()
        .map(|e| {
            e.label.as_ref().map(|l| {
                if html {
                    build_label(l, e.label_type, EDGE_WRAP, 0.0)
                } else {
                    build_svg_label(l, e.label_type, EDGE_WRAP, true, true)
                }
            })
        })
        .collect();
    let cluster_labels: Vec<Label> = fc
        .subgraphs
        .iter()
        .map(|s| {
            if html {
                build_label(&s.title, s.label_type, f64::INFINITY, 0.0)
            } else {
                build_svg_label(&s.title, s.label_type, f64::INFINITY, false, false)
            }
        })
        .collect();

    Measured {
        node_styles,
        node_labels,
        shapes,
        edge_labels,
        cluster_labels,
    }
}

/// Subgraph titles as the layout measures them: `measureGroupLabel` sets
/// them with `labelHelper`, which follows the node labels' mode.
pub(crate) fn measured_cluster_labels(fc: &Flowchart, rendered: &[Label]) -> Vec<Label> {
    if node_html_labels(fc) == html_labels(fc) {
        return rendered.to_vec();
    }
    fc.subgraphs
        .iter()
        .map(|s| {
            if node_html_labels(fc) {
                build_label(&s.title, s.label_type, f64::INFINITY, 0.0)
            } else {
                build_svg_label(&s.title, s.label_type, f64::INFINITY, true, false)
            }
        })
        .collect()
}

/// Where everything goes, by flowchart index.
struct LaidOut {
    node_centers: Vec<Point>,
    cluster_rects: Vec<Option<Rect>>,
    /// Top-left corner of each subgraph title.
    cluster_labels_at: Vec<Option<Point>>,
    /// Link label centers.
    label_centers: Vec<Option<Point>>,
    polylines: Vec<Option<Vec<Point>>>,
    bounds: (f64, f64, f64, f64),
    /// The boxes of the link labels and of the nodes, each group's united
    /// as `getBBox` unites them (laid out by `elk_geometry` only).
    boxes: Option<(Option<RectF>, Option<RectF>)>,
}

/// The layout of the crate's layered engine (`dagre` and `swimlane` layouts).
fn old_geometry(
    fc: &Flowchart,
    graph: &Graph,
    edge_labels: &[Option<Label>],
    cluster_labels: &[Label],
) -> LaidOut {
    let swimlane = fc.config.layout.as_deref() == Some("swimlane");
    let geo = if swimlane {
        super::swimlane_legacy::geometry(graph, &fc.config)
    } else {
        elk::geometry(graph)
    };
    let Geometry {
        node_rects,
        cluster_rects,
        label_rects,
        mut polylines,
        bounds: (mut x0, y0, mut x1, y1),
    } = geo;
    // Mermaid moves each link end from the node's box onto its outline,
    // along the link's first segment.
    if !swimlane {
        for (k, e) in fc.edges.iter().enumerate() {
            let Some(line) = polylines[k].as_mut() else {
                continue;
            };
            let n = line.len();
            if n < 2 {
                continue;
            }
            if let EdgeEnd::Node(i) = e.from {
                if let Some(p) = attach_point(fc.nodes[i].shape, &node_rects[i], line[0], line[1]) {
                    line[0] = p;
                }
            }
            if let EdgeEnd::Node(i) = e.to {
                if let Some(p) =
                    attach_point(fc.nodes[i].shape, &node_rects[i], line[n - 1], line[n - 2])
                {
                    line[n - 1] = p;
                }
            }
        }
    }
    // A diamond is drawn half a pixel right of its box.
    let diamond = |i: usize| fc.nodes[i].shape == NodeShape::Diamond;
    let at_left = |v: f64| (v - x0).abs() < 1e-9;
    let left_is_diamond = (0..fc.nodes.len())
        .filter(|&i| at_left(node_rects[i].x))
        .all(diamond)
        && (0..fc.nodes.len()).any(|i| at_left(node_rects[i].x))
        && cluster_rects.iter().flatten().all(|r| !at_left(r.x))
        && polylines.iter().flatten().flatten().all(|p| !at_left(p.x));
    if left_is_diamond {
        x0 += 0.5;
    }
    for (i, r) in node_rects.iter().enumerate() {
        if diamond(i) {
            x1 = x1.max(r.x + r.w + 0.5);
        }
    }
    let node_centers = node_rects.iter().map(Rect::center).collect();
    let cluster_labels_at = cluster_rects
        .iter()
        .zip(cluster_labels)
        .map(|(r, l)| {
            r.map(|r| Point {
                x: r.x + (r.w - l.width) / 2.0,
                y: r.y,
            })
        })
        .collect();
    // ELK sizes the label box in whole pixels; Mermaid centers the real
    // label in its top-left corner box.
    let label_centers = label_rects
        .iter()
        .zip(edge_labels)
        .map(|(r, l)| match (r, l) {
            (Some(r), Some(l)) => Some(Point {
                x: r.x + l.width / 2.0,
                y: r.y + l.height / 2.0,
            }),
            _ => None,
        })
        .collect();
    LaidOut {
        node_centers,
        cluster_rects,
        cluster_labels_at,
        label_centers,
        polylines,
        bounds: (x0, y0, x1, y1),
        boxes: None,
    }
}

/// An empty subgraph as dagre draws it: `recursiveRender` inserts a group
/// without children as an ordinary node of its `rect` shape.
struct GroupNode {
    node: Node,
    label: Label,
    shape: Shape,
    label_style: String,
}

/// The empty subgraphs a dagre layout draws as nodes (with HTML labels and
/// the neo look).
fn group_nodes(fc: &Flowchart, collapse: &super::elk_layout::Collapse) -> Vec<Option<GroupNode>> {
    let drawn = fc.config.layout.as_deref() == Some("dagre")
        && node_html_labels(fc)
        && super::hand_drawn::Hd::of(fc).is_none();
    let mut out: Vec<Option<GroupNode>> = Vec::with_capacity(fc.subgraphs.len());
    for (s, sg) in fc.subgraphs.iter().enumerate() {
        let empty = drawn
            && !collapse.is_node(s)
            && !collapse.hidden(s)
            && !fc.nodes.iter().any(|n| n.subgraph == Some(s))
            && !fc.subgraphs.iter().any(|c| c.parent == Some(s));
        if !empty {
            out.push(None);
            continue;
        }
        // `cssCompiledStyles`: the subgraph's classes alone.
        let props: Vec<(String, String)> = sg
            .classes
            .iter()
            .filter_map(|name| fc.class_defs.iter().find(|c| &c.name == name))
            .flat_map(|c| c.styles.iter().cloned())
            .collect();
        let (style, label_style) = split_styles(&props);
        // No `minWidth` for a group.
        let label = build_label(&sg.title, sg.label_type, NODE_WRAP, 0.0);
        let shape = shape(NodeShape::Rect, &label, &style);
        let node = Node {
            id: sg.id.clone(),
            label: sg.title.clone(),
            label_type: sg.label_type,
            shape: NodeShape::Rect,
            classes: sg.classes.clone(),
            subgraph: sg.parent,
            ..Node::default()
        };
        out.push(Some(GroupNode {
            node,
            label,
            shape,
            label_style,
        }));
    }
    out
}

/// The layout of Mermaid's ELK integration.
#[allow(clippy::too_many_arguments)]
fn elk_geometry(
    fc: &Flowchart,
    pl: &super::elk_layout::Placement,
    shapes: &[Shape],
    edge_labels: &[Option<Label>],
    cluster_labels: &[Label],
    collapsed_sizes: &[Option<(f64, f64)>],
    collapsed_rough: &[Option<CollapsedRough>],
    groups: &[Option<GroupNode>],
) -> LaidOut {
    let origin = Point { x: 0.0, y: 0.0 };
    // `getSubGraphTitleMargins`.
    let margin = |side: &str| {
        fc.config
            .raw
            .as_ref()
            .and_then(|r| r.path(&format!("flowchart.subGraphTitleMargin.{side}")))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
    };
    let (title_top, title_total) = (margin("top"), margin("top") + margin("bottom"));
    let node_centers: Vec<Point> = pl.nodes.iter().map(|c| c.unwrap_or(origin)).collect();
    let node_rects: Vec<Rect> = node_centers
        .iter()
        .zip(shapes)
        .map(|(c, s)| Rect::around(*c, f64::from(s.w as f32), f64::from(s.h as f32)))
        .collect();
    // `clusters.js` `rect`: the frame is at least as wide as the title.
    let mut cluster_rects = vec![None; fc.subgraphs.len()];
    let mut cluster_labels_at = vec![None; fc.subgraphs.len()];
    for (s, c) in pl.clusters.iter().enumerate() {
        let Some((c, w, h)) = *c else { continue };
        let l = &cluster_labels[s];
        let width = if w <= l.width + 8.0 { l.width + 8.0 } else { w };
        cluster_rects[s] = Some(Rect {
            x: c.x - width / 2.0,
            y: c.y - h / 2.0,
            w: width,
            h,
        });
        cluster_labels_at[s] = Some(Point {
            x: c.x - l.width / 2.0,
            y: c.y - h / 2.0 + title_top,
        });
    }
    let label_centers: Vec<Option<Point>> = pl
        .labels
        .iter()
        .zip(edge_labels)
        .map(|(c, l)| {
            l.as_ref().and(*c).map(|c| Point {
                x: c.x,
                y: c.y + title_total / 2.0,
            })
        })
        .collect();
    // The SVG's bounding box.
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut add = |ax: f64, ay: f64, bx: f64, by: f64| {
        x0 = x0.min(ax);
        y0 = y0.min(ay);
        x1 = x1.max(bx);
        y1 = y1.max(by);
    };
    // The hand-drawn look measures its sketchy frames and link paths
    // instead.
    let hand_drawn = fc.config.look.as_deref() == Some("handDrawn");
    // dagre: the offset of the `<g class="root">` holding each item.
    let shifts = pl.dagre_root.as_ref().map(|(_, s)| s);
    let zero = Point { x: 0.0, y: 0.0 };
    // The nodes' boxes, in their order in `<g class="nodes">`.
    let mut node_boxes: Vec<RectF> = Vec::new();
    let mut collapsed_boxes: Vec<RectF> = Vec::new();
    for (i, r) in node_rects.iter().enumerate() {
        if pl.nodes[i].is_none() {
            continue;
        }
        let dx = if fc.nodes[i].shape == NodeShape::Diamond {
            0.5
        } else {
            0.0
        };
        let o = shifts.map_or(zero, |s| s.nodes[i]);
        if let Some((bx, by, bw, bh)) = shapes[i].bbox {
            // Chromium maps the outline's single-precision box through the
            // node's translation.
            let c = node_centers[i];
            let (tx, ty) = (c.x + o.x, c.y + o.y);
            // The translation as Blink reads it from the attribute, when
            // the node is its only transform.
            let t = |v: f64| {
                if o.x == 0.0 && o.y == 0.0 {
                    super::path_length::blink_number(&js(v).to_string())
                } else {
                    v as f32
                }
            };
            let m = RectF::from_f64((bx, by, bw, bh)).translate(t(tx), t(ty));
            node_boxes.push(m);
            add(
                f64::from(m.x),
                f64::from(m.y),
                f64::from(m.x + m.w),
                f64::from(m.y + m.h),
            );
            continue;
        }
        let c = node_centers[i];
        let m = if fc.nodes[i].shape == NodeShape::Rect && o.x == 0.0 && o.y == 0.0 && !hand_drawn {
            // Blink reads the rectangle and the node's translation in single
            // precision, then maps the box through it.
            // (The rectangle's attributes through the CSS length fast
            // path, the translation through the SVG number parser.)
            let b = |v: f64| super::path_length::blink_number(&js(v).to_string());
            let l = crate::svg::css_length;
            RectF {
                x: l(-shapes[i].w / 2.0),
                y: l(-shapes[i].h / 2.0),
                w: l(shapes[i].w),
                h: l(shapes[i].h),
            }
            .translate(b(c.x), b(c.y))
        } else {
            // The shape's own box, single precision, through the node's
            // translation.
            RectF::from_f64((r.x - c.x + dx, r.y - c.y, r.w, r.h))
                .translate((c.x + o.x) as f32, (c.y + o.y) as f32)
        };
        node_boxes.push(m);
        add(
            f64::from(m.x),
            f64::from(m.y),
            f64::from(m.x + m.w),
            f64::from(m.y + m.h),
        );
    }
    for (s, g) in groups.iter().enumerate() {
        let (Some(g), Some(c)) = (g, pl.group_nodes.get(s).copied().flatten()) else {
            continue;
        };
        let o = shifts.map_or(zero, |sh| sh.nodes[fc.nodes.len() + s]);
        let b = |v: f64| super::path_length::blink_number(&js(v).to_string());
        let l = crate::svg::css_length;
        let (w, h) = (g.shape.w, g.shape.h);
        let m = RectF {
            x: l(-w / 2.0),
            y: l(-h / 2.0),
            w: l(w),
            h: l(h),
        }
        .translate(b(c.x + o.x), b(c.y + o.y));
        node_boxes.push(m);
        add(
            f64::from(m.x),
            f64::from(m.y),
            f64::from(m.x + m.w),
            f64::from(m.y + m.h),
        );
    }
    for (s, r) in cluster_rects.iter().enumerate() {
        let Some(r) = r.as_ref().filter(|_| !hand_drawn) else {
            continue;
        };
        let o = shifts.map_or(zero, |sh| sh.clusters[s]);
        add(r.x + o.x, r.y + o.y, r.x + r.w + o.x, r.y + r.h + o.y);
    }
    for (s, (c, size)) in pl.collapsed.iter().zip(collapsed_sizes).enumerate() {
        if let (Some(c), Some((_, Some((bx, by, bw, bh))))) = (c, &collapsed_rough[s]) {
            // The hand-drawn outline's box, through the node's translation.
            let m = RectF::from_f64((*bx, *by, *bw, *bh)).translate(c.x as f32, c.y as f32);
            collapsed_boxes.push(m);
            add(
                f64::from(m.x),
                f64::from(m.y),
                f64::from(m.x + m.w),
                f64::from(m.y + m.h),
            );
            continue;
        }
        if let (Some(c), Some((w, h))) = (c, size) {
            add(c.x - w / 2.0, c.y - h / 2.0, c.x + w / 2.0, c.y + h / 2.0);
        }
    }
    // `<g class="edgePaths">`: the paths' boxes united one by one, each
    // union widened as `SetByBounds` does.
    let mut edge_paths: Option<crate::rough::RectF> = None;
    let order: Vec<usize> = pl
        .edge_order
        .clone()
        .unwrap_or_else(|| (0..pl.points.len()).collect());
    for &k in &order {
        let Some(line) = pl.points[k].as_ref().filter(|_| !hand_drawn) else {
            continue;
        };
        let o = shifts.map_or(zero, |s| s.edges[k]);
        let mut b = (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        let mut grow = |x: f64, y: f64| {
            b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
        };
        if let Some(r) = pl.layered.as_ref().and_then(|l| l[k].as_ref()) {
            // The path spells its points with two decimals.
            let r2 = crate::layered::route_path::round2;
            for p in r.drawn_points() {
                grow(r2(p.x), r2(p.y));
            }
        } else {
            for p in drawn_points(&fc.edges[k], line) {
                grow(p.x + o.x, p.y + o.y);
            }
        }
        if b.0 <= b.2 {
            let r = path_box(b);
            edge_paths = Some(edge_paths.map_or(r, |e| e.union(r)));
        }
    }
    if let Some(e) = edge_paths {
        let (x, y) = (f64::from(e.x), f64::from(e.y));
        add(x, y, f64::from(e.x + e.w), f64::from(e.y + e.h));
    }
    let mut labels_box: Option<RectF> = None;
    for &k in &order {
        if let (Some(c), Some(l)) = (&label_centers[k], &edge_labels[k]) {
            if l.width > 0.0 || l.height > 0.0 {
                let o = shifts.map_or(zero, |s| s.edges[k]);
                // `<foreignObject>` in its `translate(-w/2, -h/2)`, in the
                // label's.
                let m = RectF::from_f64((0.0, 0.0, l.width, l.height))
                    .translate((-l.width / 2.0) as f32, (-l.height / 2.0) as f32)
                    .translate((c.x + o.x) as f32, (c.y + o.y) as f32);
                labels_box = Some(labels_box.map_or(m, |b| b.union(m)));
                add(
                    c.x - l.width / 2.0 + o.x,
                    c.y - l.height / 2.0 + o.y,
                    c.x + l.width / 2.0 + o.x,
                    c.y + l.height / 2.0 + o.y,
                );
            }
        }
    }
    if x0 > x1 {
        (x0, y0, x1, y1) = (0.0, 0.0, 0.0, 0.0);
    }

    LaidOut {
        node_centers,
        cluster_rects,
        cluster_labels_at,
        label_centers,
        polylines: pl.points.clone(),
        bounds: (x0, y0, x1, y1),
        boxes: Some((
            labels_box,
            collapsed_boxes
                .into_iter()
                .rev()
                .chain(node_boxes)
                .reduce(RectF::union),
        )),
    }
}

/// d3's `line().curve(curveBasis)` (path numbers rounded to 3 digits).
pub(crate) fn d3_basis(points: &[Point]) -> String {
    let r = |v: f64| {
        let k = v * 1000.0;
        let f = k.floor();
        js((if k - f >= 0.5 { f + 1.0 } else { f }) / 1000.0).to_string()
    };
    let mut d = String::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    let mut state = 0;
    let curve = |d: &mut String, x0: f64, y0: f64, x1: f64, y1: f64, x: f64, y: f64| {
        let _ = write!(
            d,
            "C{},{},{},{},{},{}",
            r((2.0 * x0 + x1) / 3.0),
            r((2.0 * y0 + y1) / 3.0),
            r((x0 + 2.0 * x1) / 3.0),
            r((y0 + 2.0 * y1) / 3.0),
            r((x0 + 4.0 * x1 + x) / 6.0),
            r((y0 + 4.0 * y1 + y) / 6.0)
        );
    };
    for p in points {
        let (x, y) = (p.x, p.y);
        match state {
            0 => {
                state = 1;
                let _ = write!(d, "M{},{}", r(x), r(y));
            }
            1 => state = 2,
            2 => {
                state = 3;
                let _ = write!(
                    d,
                    "L{},{}",
                    r((5.0 * x0 + x1) / 6.0),
                    r((5.0 * y0 + y1) / 6.0)
                );
                curve(&mut d, x0, y0, x1, y1, x, y);
            }
            _ => curve(&mut d, x0, y0, x1, y1, x, y),
        }
        x0 = x1;
        x1 = x;
        y0 = y1;
        y1 = y;
    }
    match state {
        3 => {
            curve(&mut d, x0, y0, x1, y1, x1, y1);
            let _ = write!(d, "L{},{}", r(x1), r(y1));
        }
        2 => {
            let _ = write!(d, "L{},{}", r(x1), r(y1));
        }
        _ => {}
    }
    d
}

/// `utils.isLabelCoordinateInPath`.
pub(crate) fn label_coordinate_in_path(p: Point, d: &str) -> bool {
    use crate::dagre::mermaid::js_round;
    let mut sanitized = String::with_capacity(d.len());
    let b = d.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
                i += 1;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                let v: f64 = d[start..i].parse().unwrap_or(0.0);
                sanitized.push_str(&js(js_round(v)).to_string());
            } else {
                sanitized.push_str(&d[start..i]);
            }
        } else {
            sanitized.push(b[i] as char);
            i += 1;
        }
    }
    sanitized.contains(&js(js_round(p.x)).to_string())
        || sanitized.contains(&js(js_round(p.y)).to_string())
}

/// `fixCorners`.
pub(crate) fn fix_corners(points: &[Point]) -> Vec<Point> {
    let mut corners = Vec::new();
    for i in 1..points.len().saturating_sub(1) {
        let (prev, cur, next) = (points[i - 1], points[i], points[i + 1]);
        if (prev.x == cur.x
            && cur.y == next.y
            && (cur.x - next.x).abs() > 5.0
            && (cur.y - prev.y).abs() > 5.0)
            || (prev.y == cur.y
                && cur.x == next.x
                && (cur.x - prev.x).abs() > 5.0
                && (cur.y - next.y).abs() > 5.0)
        {
            corners.push(i);
        }
    }
    let adjacent = |a: Point, b: Point, dist: f64| {
        let xd = b.x - a.x;
        let yd = b.y - a.y;
        let len = (xd * xd + yd * yd).sqrt();
        let ratio = dist / len;
        Point {
            x: b.x - ratio * xd,
            y: b.y - ratio * yd,
        }
    };
    let mut out = Vec::new();
    for i in 0..points.len() {
        if !corners.contains(&i) {
            out.push(points[i]);
            continue;
        }
        let (prev, next, corner) = (points[i - 1], points[i + 1], points[i]);
        let np = adjacent(prev, corner, 5.0);
        let nn = adjacent(next, corner, 5.0);
        let xd = nn.x - np.x;
        let yd = nn.y - np.y;
        out.push(np);
        let a = 2.0f64.sqrt() * 2.0;
        let mut nc = corner;
        if (next.x - prev.x).abs() > 10.0 && (next.y - prev.y).abs() >= 10.0 {
            let r = 5.0;
            nc = if corner.x == np.x {
                Point {
                    x: if xd < 0.0 { np.x - r + a } else { np.x + r - a },
                    y: if yd < 0.0 { np.y - a } else { np.y + a },
                }
            } else {
                Point {
                    x: if xd < 0.0 { np.x - a } else { np.x + a },
                    y: if yd < 0.0 { np.y - r + a } else { np.y + r - a },
                }
            };
        }
        out.push(nc);
        out.push(nn);
    }
    out
}

/// A link's points as drawn: pulled back from the point markers.
fn drawn_points(e: &super::Edge, line: &[Point]) -> Vec<Point> {
    let mut pts = line.to_vec();
    let n = pts.len();
    if n >= 2 {
        if e.start == Arrow::Point {
            pts[0] = pull(pts[0], pts[1], 4.0);
        }
        if e.end == Arrow::Point {
            pts[n - 1] = pull(pts[n - 1], pts[n - 2], 4.0);
        }
    }
    pts
}

/// `applyElkLineJumps`: the hops where ELK edges cross.
fn apply_line_hops(
    data: &crate::elk::mermaid::LayoutData,
    fc: &Flowchart,
    polylines: &[Option<Vec<Point>>],
    paths: &mut [(usize, String, String, String, String)],
    grid: bool,
) {
    use crate::elk::mermaid::line_hops::{apply_elk_line_jumps, apply_grid_line_jumps};
    use crate::elk::mermaid::line_jump::{rewrite_dasharray_style, RenderedEdgePath};
    let rendered: Vec<RenderedEdgePath> = paths
        .iter()
        .map(|(k, d, _, style, _)| RenderedEdgePath {
            id: fc.edges[*k].id.clone(),
            data_points: polylines[*k].as_ref().map(|line| {
                line.iter()
                    .map(|p| crate::elk::mermaid::P::new(p.x, p.y))
                    .collect()
            }),
            d: d.clone(),
            style: style.clone(),
        })
        .collect();
    let rewrites = if grid {
        apply_grid_line_jumps(data, &rendered)
    } else {
        apply_elk_line_jumps(data, &rendered)
    };
    for rw in rewrites {
        let path = &mut paths[rw.path];
        if let Some((s, e)) = rw.dasharray {
            let len = f64::from(super::path_length::chromium_length(&rw.d));
            path.3 = rewrite_dasharray_style(&path.3, len, s, e);
        }
        path.1 = rw.d;
    }
}

/// The box `getBBox` gives a path spanning these bounds: Blink reads the
/// numbers in single precision, Skia's bounds become a `RectF` (see
/// [`crate::rough::RectF::from_path_bounds`]).
fn path_box((x0, y0, x1, y1): (f64, f64, f64, f64)) -> crate::rough::RectF {
    let read = |v: f64| super::path_length::blink_number(&js(v).to_string());
    crate::rough::RectF::from_path_bounds(read(x0), read(y0), read(x1), read(y1))
}

/// A collapsed subgraph's hand-drawn outline and its box.
type CollapsedRough = (String, Option<(f64, f64, f64, f64)>);

/// `collapsedGroup.ts`: the box around a collapsed subgraph's title.
fn collapsed_size(label: &Label) -> (f64, f64) {
    (
        (label.width + 16.0).max(80.0),
        label.height + 8.0 + 20.0 + 16.0,
    )
}

/// `collapsedGroup.ts`: a subgraph drawn as one compact node; `rough`, the
/// hand-drawn look's outline.
#[allow(clippy::too_many_arguments)]
fn write_collapsed(
    out: &mut String,
    id: &str,
    fc: &Flowchart,
    s: usize,
    label: &Label,
    c: Point,
    theme: &crate::theme::Theme,
    declared: usize,
    rough: Option<&str>,
) {
    let sg = &fc.subgraphs[s];
    let classes: String = sg.classes.iter().map(|c| format!(" {}", esc(c))).collect();
    let color = if matches!(theme.name.as_str(), "redux-color" | "redux-dark-color") {
        format!(r#" data-color-id="color-{}""#, declared % CLUSTER_COLORS)
    } else {
        String::new()
    };
    let (fill, stroke) = (theme.s("clusterBkg"), theme.s("clusterBorder"));
    let (w, h) = collapsed_size(label);
    let (x, y) = (-w / 2.0, -h / 2.0);
    if let Some(rough) = rough {
        let _ = write!(
            out,
            r#"<g class="rough-node{classes}" id="{id}-{}"{color} data-look="handDrawn" transform="translate({}, {})">{rough}"#,
            esc(&sg.id),
            js(c.x),
            js(c.y),
        );
    } else {
        let _ = write!(
            out,
            r#"<g class="node{classes}" id="{id}-{}"{color} data-look="neo" transform="translate({}, {})"><rect class="basic label-container collapsed-group" style="" rx="8" ry="8" x="{}" y="{}" width="{}" height="{}" fill="{}" stroke="{}"></rect>"#,
            esc(&sg.id),
            js(c.x),
            js(c.y),
            js(x),
            js(y),
            js(w),
            js(h),
            esc(&fill),
            esc(&stroke)
        );
    }
    let _ = write!(
        out,
        r#"<g class="label" style="" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}">{}</foreignObject></g>"#,
        js(-label.width / 2.0),
        js(-label.height / 2.0 - 14.0),
        js(label.width),
        js(label.height),
        label_div(label, Some(NODE_WRAP), 0.0, "", "nodeLabel")
    );
    let sep = y + 8.0 + label.height + 8.0;
    let _ = write!(
        out,
        r#"<line class="collapsed-separator" x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-dasharray="3, 3"></line>"#,
        js(x + 8.0),
        js(sep),
        js(x + w - 8.0),
        js(sep),
        esc(&stroke)
    );
    for dx in [-10, 0, 10] {
        let _ = write!(
            out,
            r#"<circle class="collapsed-indicator" cx="{dx}" cy="{}" r="2.5" fill="{}"></circle>"#,
            js(sep + 10.0),
            esc(&stroke)
        );
    }
    out.push_str("</g>");
}

/// A length as the CSSOM serializes it: at most six significant digits.
fn css_px(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return js(v).to_string();
    }
    let digits = 6 - (v.abs().log10().floor() as i32 + 1);
    let s = format!("{:.*}", digits.max(0) as usize, v);
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    s
}

fn render_svg(fc: &Flowchart, o: &RenderOptions, theme: &crate::theme::Theme) -> String {
    let html = html_labels(fc);
    let id = esc(&o.id_prefix);
    let dir = fc.direction;

    let Measured {
        node_styles,
        node_labels,
        shapes,
        edge_labels,
        cluster_labels,
    } = measure(fc);

    // Layout and link routes.
    let gnodes: Vec<GNode> = shapes
        .iter()
        .zip(&fc.nodes)
        .map(|(s, n)| GNode {
            w: s.w,
            h: s.h,
            cluster: n.subgraph,
        })
        .collect();
    let end = |e: EdgeEnd| match e {
        EdgeEnd::Node(i) => End::Node(i),
        EdgeEnd::Subgraph(s) => End::Cluster(s),
    };
    let swimlane = fc.config.layout.as_deref() == Some("swimlane");
    let gedges: Vec<GEdge> = fc
        .edges
        .iter()
        .zip(&edge_labels)
        .map(|(e, l)| GEdge {
            from: end(e.from),
            to: end(e.to),
            // Mermaid does not hand link lengths to ELK.
            min_len: if swimlane { e.length } else { 1 },
            label: l.as_ref().map(|l| (l.width, l.height)),
        })
        .collect();
    let gclusters: Vec<GCluster> = fc
        .subgraphs
        .iter()
        .zip(&cluster_labels)
        .map(|(s, l)| GCluster {
            parent: s.parent,
            title: (l.width, l.height),
        })
        .collect();
    let extent = |i: usize, w: f64, h: f64, vertical: bool, d: f64, forward: bool| {
        half_extent(fc.nodes[i].shape, w, h, vertical, d, forward)
    };
    let graph = Graph {
        dir,
        nodes: &gnodes,
        edges: &gedges,
        clusters: &gclusters,
        spacing: Spacing {
            node: NODE_SPACING,
            rank: RANK_SPACING,
            edge: EDGE_SPACING,
            cluster_padding: CLUSTER_PADDING,
            title_gap: CLUSTER_TITLE_GAP,
            margin: MARGIN,
        },
        extent: &extent,
    };
    // `@{ view: collapsed }` subgraphs: their titles and sizes
    // (`collapsedGroup.ts`).
    let collapse = super::elk_layout::Collapse::new(fc);
    let collapsed_labels: Vec<Option<Label>> = fc
        .subgraphs
        .iter()
        .enumerate()
        .map(|(s, sg)| {
            collapse
                .is_node(s)
                .then(|| build_label(&sg.title, sg.label_type, NODE_WRAP, 0.0))
        })
        .collect();
    // The hand-drawn look draws them with rough.js, sized by the drawing.
    let collapsed_rough: Vec<Option<CollapsedRough>> = match super::hand_drawn::Hd::of(fc) {
        Some(hd) => collapsed_labels
            .iter()
            .map(|l| {
                l.as_ref().map(|l| {
                    let (w, h) = collapsed_size(l);
                    super::hand_drawn::collapsed_group(
                        w,
                        h,
                        &theme.s("clusterBkg"),
                        &theme.s("clusterBorder"),
                        &hd,
                    )
                })
            })
            .collect(),
        None => vec![None; collapsed_labels.len()],
    };
    let collapsed_sizes: Vec<Option<(f64, f64)>> = collapsed_labels
        .iter()
        .zip(&collapsed_rough)
        .map(|(l, r)| match r {
            Some((_, Some((_, _, w, h)))) => Some((*w, *h)),
            _ => l.as_ref().map(collapsed_size),
        })
        .collect();
    let groups = group_nodes(fc, &collapse);
    let grid = fc.config.layout.as_deref() == Some("grid");
    // grid: the edge labels are helper nodes, measured as node labels.
    let edge_labels: Vec<Option<Label>> = if grid {
        fc.edges
            .iter()
            .map(|e| {
                e.label.as_deref().filter(|t| !t.is_empty()).map(|t| {
                    if node_html_labels(fc) {
                        build_label(t, e.label_type, NODE_WRAP, 0.0)
                    } else {
                        // `labelRect` passes no label type: plain text.
                        build_svg_label(t, LabelType::Text, NODE_WRAP, false, false)
                    }
                })
            })
            .collect()
    } else {
        edge_labels
    };
    let placement = if swimlane {
        None
    } else if grid {
        let measured_clusters = measured_cluster_labels(fc, &cluster_labels);
        let data = super::elk_layout::layout_data(
            fc,
            "grid",
            &shapes,
            node_outlines(fc, &node_labels, &shapes),
            &edge_labels,
            &measured_clusters,
            &collapsed_sizes,
        );
        super::elk_layout::place_grid(data, fc, &edge_labels).ok()
    } else if fc.config.layout.as_deref() == Some("layered") {
        let measured_clusters = measured_cluster_labels(fc, &cluster_labels);
        let data = super::elk_layout::layout_data(
            fc,
            "layered",
            &shapes,
            node_outlines(fc, &node_labels, &shapes),
            &edge_labels,
            &measured_clusters,
            &collapsed_sizes,
        );
        super::elk_layout::place_layered(data, fc)
    } else if fc.config.layout.as_deref() == Some("dagre") {
        let measured_clusters = measured_cluster_labels(fc, &cluster_labels);
        let data = super::elk_layout::layout_data(
            fc,
            "dagre",
            &shapes,
            node_outlines(fc, &node_labels, &shapes),
            &edge_labels,
            &measured_clusters,
            &collapsed_sizes,
        );
        let sizes: Vec<Option<(f64, f64)>> = groups
            .iter()
            .map(|g| g.as_ref().map(|g| (g.shape.w, g.shape.h)))
            .collect();
        super::elk_layout::place_dagre(data, fc, &sizes)
    } else {
        super::elk_layout::elk_algorithm(fc).and_then(|algorithm| {
            let measured_clusters = measured_cluster_labels(fc, &cluster_labels);
            let data = super::elk_layout::layout_data(
                fc,
                algorithm,
                &shapes,
                node_outlines(fc, &node_labels, &shapes),
                &edge_labels,
                &measured_clusters,
                &collapsed_sizes,
            );
            super::elk_layout::place(data, fc)
        })
    };
    let laid_out = if let Some(pl) = &placement {
        elk_geometry(
            fc,
            pl,
            &shapes,
            &edge_labels,
            &cluster_labels,
            &collapsed_sizes,
            &collapsed_rough,
            &groups,
        )
    } else {
        old_geometry(fc, &graph, &edge_labels, &cluster_labels)
    };
    let LaidOut {
        node_centers,
        cluster_rects,
        cluster_labels_at,
        mut label_centers,
        polylines,
        bounds: (mut x0, mut y0, mut x1, y1),
        boxes: pl_boxes,
    } = laid_out;
    let dagre = placement.as_ref().and_then(|pl| pl.dagre.as_ref());
    let edge_order: Vec<usize> = placement
        .as_ref()
        .and_then(|pl| pl.edge_order.clone())
        .unwrap_or_else(|| (0..fc.edges.len()).collect());
    let depth = |s: usize| elk::depth(&gclusters, s);
    let title = fc.title.as_deref().filter(|t| !t.trim().is_empty());
    let title_x = (x0 + x1) / 2.0;
    if let Some(t) = title {
        // `getBBox` of a middle-anchored `<text>`.
        let (left, right, advance) = crate::text::arial_bbox_metrics(t, 18.0);
        let start = title_x - layout_units(advance) / 2.0;
        x0 = x0.min(start + left);
        x1 = x1.max(start + right);
        y0 = y0.min(-25.0 - 16.0);
    }
    let padding = fc
        .config
        .lookup("flowchart", "diagramPadding")
        .and_then(|v| v.as_f64())
        .unwrap_or(VIEW_PADDING);
    let use_max_width = fc
        .config
        .lookup("flowchart", "useMaxWidth")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    // `getBBox()` answers in single precision.
    let hand_drawn = fc.config.look.as_deref() == Some("handDrawn");
    let size = |a: f64, b: f64| {
        if placement.is_some() && hand_drawn {
            // `RectF::SetByBounds`.
            f64::from(crate::rough::RectF::from_bounds(a as f32, 0.0, b as f32, 0.0).w)
        } else if placement.is_some() {
            f64::from(b as f32 - a as f32)
        } else {
            b - a
        }
    };
    let f = |v: f64| {
        if placement.is_some() {
            f64::from(v as f32)
        } else {
            v
        }
    };
    let role = if swimlane { "swimlane" } else { "flowchart-v2" };
    // `layered` drawn by dagre (`render.ts`).
    let fallback = if placement.as_ref().is_some_and(|pl| pl.fallback) {
        r#" data-layout-fallback="dagre""#
    } else {
        ""
    };
    // `exact`: the drawing's box, when known as `getBBox` builds it.
    let header = |x0: f64, y0: f64, x1: f64, y1: f64, exact: Option<crate::rough::RectF>| {
        let (vx, vy) = (f(x0) - padding, f(y0) - padding);
        let (vw, vh) = match exact {
            Some(r) => (
                f64::from(r.w) + 2.0 * padding,
                f64::from(r.h) + 2.0 * padding,
            ),
            None => (size(x0, x1) + 2.0 * padding, size(y0, y1) + 2.0 * padding),
        };
        let size = if use_max_width {
            format!(
                r#" width="100%" xmlns="http://www.w3.org/2000/svg"{fallback} class="flowchart" style="max-width: {}px;""#,
                js(vw)
            )
        } else {
            format!(
                r#" width="{}" xmlns="http://www.w3.org/2000/svg"{fallback} class="flowchart" height="{}""#,
                js(vw),
                js(vh)
            )
        };
        format!(
            r#"<svg id="{id}"{size} viewBox="{} {} {} {}" role="graphics-document document" aria-roledescription="{role}""#,
            js(vx),
            js(vy),
            js(vw),
            js(vh)
        )
    };

    // SVG.
    let mut out = String::with_capacity(32 * 1024);
    out.push_str(&header(x0, y0, x1, y1, None));
    let header_len = out.len();
    super::finish_svg_header(&mut out, fc, &id);
    out.push_str("<style>");
    let svg_id = crate::css::id_selector(&id);
    let style_options = crate::styles::StyleOptions {
        theme,
        look: fc.config.look.as_deref().unwrap_or("neo"),
        svg_id: &svg_id,
    };
    // The browser serializes the text of an SVG `<style>` escaped, which also
    // keeps `</style>` in a configured font or `themeCSS` from closing it.
    // (`class_css` escapes its own output.)
    let css = crate::styles::stylesheet(
        &style_options,
        &super::styles::diagram_styles(&style_options),
        &crate::styles::user_styles(&fc.config),
    );
    crate::dom::escape_text(&css, &mut out);
    out.push_str(&class_css(fc, &id));
    out.push_str("</style><g>");
    out.push_str(&MARKERS.replace("id=\"ID_", &format!("id=\"{id}_")));
    let hd = super::hand_drawn::Hd::of(fc);
    let hd_seed = hd.as_ref().map(|hd| hd.seed);
    // The hand-drawn look: the boxes of the sketchy frames and link paths.
    let mut hd_bounds: Vec<(f64, f64, f64, f64)> = Vec::new();
    // ... and how many of them are the frames, which come first.
    let mut hd_frames = 0;
    // Each part's SVG, by index; emitted flat or as dagre's root tree.
    let mut cluster_svg = vec![String::new(); fc.subgraphs.len()];

    // Clusters: outer ones first, later declarations first among equals.
    let mut draw: Vec<usize> = (0..fc.subgraphs.len()).collect();
    let declared = declaration_order(fc);
    draw.sort_by_key(|&s| (depth(s), std::cmp::Reverse(declared[s])));
    if let Some(pl) = &placement {
        draw = pl.cluster_order.clone();
    }
    for &s in &draw {
        let out = &mut cluster_svg[s];
        let Some(r) = cluster_rects[s] else { continue };
        let sg = &fc.subgraphs[s];
        let props: Vec<(String, String)> = class_props(fc, &sg.classes)
            .chain(sg.styles.iter())
            .cloned()
            .collect();
        let (style, label_style) = split_styles(&props);
        let classes: String = sg.classes.iter().map(|c| format!(" {}", esc(c))).collect();
        let l = &cluster_labels[s];
        if swimlane && sg.parent.is_none() {
            let horizontal = dir.is_horizontal();
            let band = super::swimlane_legacy::band(horizontal, l.height);
            let _ = write!(
                out,
                r#"<g class="cluster swimlane{classes}" id="{id}-{}" data-id="{}" data-et="cluster" data-look="neo" data-color-id="color-{}">"#,
                esc(&sg.id),
                esc(&sg.id),
                declared[s] % CLUSTER_COLORS
            );
            let (header, body, transform) = if horizontal {
                (
                    [r.x, r.y, band, r.h],
                    [r.x + band, r.y, (r.w - band).max(0.0), r.h],
                    format!(
                        "translate({}, {}) rotate(-90) translate({}, {})",
                        js(r.x + band / 2.0),
                        js(r.y + r.h / 2.0),
                        js(-l.width / 2.0),
                        js(-l.height / 2.0)
                    ),
                )
            } else {
                (
                    [r.x, r.y, r.w, band],
                    [r.x, r.y + band, r.w, (r.h - band).max(0.0)],
                    format!(
                        "translate({}, {})",
                        js(r.x + (r.w - l.width) / 2.0),
                        js(r.y + (band - l.height) / 2.0)
                    ),
                )
            };
            for (class, [x, y, w, h]) in [("swimlane-body", body), ("swimlane-title", header)] {
                let _ = write!(
                    out,
                    r#"<rect class="{class}" style="{}" x="{}" y="{}" width="{}" height="{}"></rect>"#,
                    esc(&style),
                    js(x),
                    js(y),
                    js(w),
                    js(h)
                );
            }
            let _ = write!(
                out,
                r#"<g class="cluster-label swimlane-label"{} transform="{transform}"><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
                if label_style.is_empty() {
                    String::new()
                } else {
                    style_attr(&label_style)
                },
                js(l.width),
                js(l.height),
                label_div(l, None, 0.0, "", "nodeLabel")
            );
            continue;
        }
        let hd_frame = hd.as_ref().map(|hd| {
            let (svg, b) = super::hand_drawn::cluster(fc, sg, (r.x, r.y, r.w, r.h), hd);
            hd_bounds.extend(b);
            hd_frames = hd_bounds.len();
            svg
        });
        let _ = write!(
            out,
            r#"<g class="cluster{classes}" id="{id}-{}" data-look="{}"{}>"#,
            esc(&sg.id),
            if hd.is_some() { "handDrawn" } else { "neo" },
            // `stampColorSlot`: only the color themes carry a palette.
            if matches!(theme.name.as_str(), "redux-color" | "redux-dark-color") {
                format!(r#" data-color-id="color-{}""#, declared[s] % CLUSTER_COLORS)
            } else {
                String::new()
            },
        );
        match hd_frame {
            Some(svg) => out.push_str(&svg),
            None => {
                let _ = write!(
                    out,
                    r#"<rect style="{}" x="{}" y="{}" width="{}" height="{}"></rect>"#,
                    esc(&style),
                    js(r.x),
                    js(r.y),
                    js(r.w),
                    js(r.h)
                );
            }
        }
        if let Some(t) = &l.svg {
            let _ = write!(
                out,
                r#"<g class="cluster-label" transform="translate({}, {})">{}</g></g>"#,
                js(cluster_labels_at[s].map_or(r.x, |p| p.x)),
                js(cluster_labels_at[s].map_or(r.y, |p| p.y)),
                svg_text_group(t, false, r#" style="stroke: none""#, "")
            );
            continue;
        }
        let _ = write!(
            out,
            r#"<g class="cluster-label" transform="translate({}, {})"><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
            js(cluster_labels_at[s].map_or(r.x, |p| p.x)),
            js(cluster_labels_at[s].map_or(r.y, |p| p.y)),
            js(l.width),
            js(l.height),
            {
                // `clusters.js`: the label styles go on the span; a markdown
                // title is laid out at the frame's width.
                let width = placement
                    .as_ref()
                    .filter(|_| l.markdown)
                    .and_then(|pl| pl.clusters[s])
                    .map(|(_, w, _)| w);
                let div = match width {
                    Some(w) => label_div(l, Some(w), 0.0, "", "nodeLabel")
                        .replacen(
                            &format!("max-width: {}px;", js(w)),
                            &format!("max-width: {}px;", css_px(w)),
                            1,
                        )
                        .replacen("nodeLabel markdown-node-label", "nodeLabel", 1),
                    None => label_div(l, None, 0.0, "", "nodeLabel"),
                };
                if label_style.is_empty() {
                    div
                } else {
                    div.replacen(
                        r#"<span class="nodeLabel">"#,
                        &format!(r#"<span class="nodeLabel" style="{}">"#, esc(&label_style)),
                        1,
                    )
                }
            }
        );
    }
    let mut colored_markers: Vec<(String, String)> = Vec::new();

    let default_curve = fc.default_curve.clone().or_else(|| {
        fc.config
            .lookup("flowchart", "curve")
            .and_then(|v| v.as_str())
            .map(str::to_string)
    });
    let hops = swimlane
        .then(|| fc.config.lookup("swimlane", "lineHops"))
        .flatten();
    let draw_hops = swimlane
        && !hops
            .and_then(|value| value.as_bool())
            .is_some_and(|value| !value);
    let hop_gap = hops.and_then(|value| value.as_str()) == Some("gap");
    // Each drawn path: `d`, the attributes up to `style`, `style`, the rest.
    let mut paths: Vec<(usize, String, String, String, String)> = Vec::new();
    for (k, e) in edge_order.iter().map(|&k| (k, &fc.edges[k])) {
        let Some(line) = &polylines[k] else { continue };
        if line.len() < 2 {
            continue;
        }
        let dg = dagre.and_then(|d| d[k].as_ref());
        let routed = placement
            .as_ref()
            .and_then(|pl| pl.layered.as_ref())
            .and_then(|l| l[k].as_ref());
        let mut pts = match dg {
            // `insertEdge`: `fixCorners` unless the curve is `rounded`.
            Some(dg)
                if placement
                    .as_ref()
                    .is_some_and(|pl| pl.curves[k].as_deref() == Some("rounded")) =>
            {
                dg.points.clone()
            }
            Some(dg) => fix_corners(&dg.points),
            None => line.clone(),
        };
        if pts.len() < 2 {
            continue;
        }
        let n = pts.len();
        // A routed (`layered`) path trims its own ends.
        if e.start == Arrow::Point && routed.is_none() {
            pts[0] = pull(pts[0], pts[1], 4.0);
        }
        if e.end == Arrow::Point && routed.is_none() {
            pts[n - 1] = pull(pts[n - 1], pts[n - 2], 4.0);
        }
        // ELK draws its routes `rounded`, and its straight fallback `linear`.
        let curve = match &placement {
            Some(pl) => pl.curves[k].clone(),
            None => e.curve.clone().or_else(|| default_curve.clone()),
        };
        let hopped = if draw_hops && curve.as_deref() != Some("basis") {
            super::swimlane_legacy::hopped_path(&pts, &polylines[..k], hop_gap)
        } else {
            None
        };
        let grid_path = placement
            .as_ref()
            .and_then(|pl| pl.grid_paths.as_ref())
            .and_then(|p| p[k].clone());
        let (d, len) = if let Some(d) = grid_path {
            (d, 1.0)
        } else if let Some(r) = routed {
            (r.path.d.clone(), 1.0)
        } else if let Some(d) = hopped {
            (d, rounded_length(&pts))
        } else {
            match curve.as_deref() {
                Some("basis") if dg.is_some() => (d3_basis(&pts), rounded_length(&pts)),
                Some("basis") => (basis_path(&pts), rounded_length(&pts)),
                Some("linear") => {
                    let mut d = String::new();
                    for (i, p) in pts.iter().enumerate() {
                        let _ = write!(
                            d,
                            "{}{},{}",
                            if i == 0 { "M" } else { "L" },
                            js(p.x),
                            js(p.y)
                        );
                    }
                    (d, pts.windows(2).map(|w| dist(w[0], w[1])).sum())
                }
                _ => (rounded_path(&pts), rounded_length(&pts)),
            }
        };
        // `resolveEdgeLabelPosition`: a route clipped at a cluster, or whose
        // middle point the path misses, moves the label along.
        if let (Some(dg), Some(c)) = (dg, label_centers[k]) {
            let mid = dg.points.get(dg.points.len() / 2).copied();
            let changed = dg.changed || mid.is_some_and(|p| !label_coordinate_in_path(p, &d));
            if changed {
                use crate::dagre::mermaid::calc_label_position;
                if let (Some(u), Some(o)) = (
                    calc_label_position(&dg.points),
                    calc_label_position(&dg.original),
                ) {
                    label_centers[k] = Some(Point {
                        x: c.x + (u.x - o.x),
                        y: c.y + (u.y - o.y),
                    });
                }
            }
        }
        // Mermaid measures the drawn path with `getTotalLength()`.
        let len = if len > 0.0 {
            f64::from(super::path_length::chromium_length(&d))
        } else {
            len
        };
        let (thickness, pattern) = match e.stroke {
            Stroke::Normal => ("normal", "solid"),
            Stroke::Thick => ("thick", "solid"),
            Stroke::Dotted => ("normal", "dotted"),
            Stroke::Invisible => ("invisible", "solid"),
        };
        let animated = e.animate || e.animation.is_some();
        let animation_class = if animated {
            format!(
                " edge-animation-{}",
                e.animation
                    .as_deref()
                    .filter(|a| !a.is_empty())
                    .unwrap_or("fast")
            )
        } else {
            String::new()
        };
        let link_class = if e.stroke == Stroke::Invisible {
            ""
        } else {
            " edge-thickness-normal edge-pattern-solid flowchart-link"
        };
        let (os, oe) = (marker_gap(e.start), marker_gap(e.end));
        let mut style = String::new();
        // The hand-drawn look: `rc.path(linePath, { roughness: 0.3 })`.
        let (d, hd_head) = match hd_seed {
            Some(seed) => {
                let mut o = crate::rough::Options::default();
                o.roughness = 0.3;
                o.seed = seed;
                let shape = crate::rough::path(&d, &o);
                if let Some((bx, by, bw, bh)) = shape.bbox() {
                    let r = crate::rough::RectF::from_f64((bx, by, bw, bh));
                    hd_bounds.push((f64::from(r.x), f64::from(r.y), bw, bh));
                }
                let d = shape.sets.first().map(|s| s.to_path()).unwrap_or_default();
                (d, r##"stroke="#000" stroke-width="1" fill="none" "##)
            }
            None => (d, ""),
        };
        let hand_drawn = hd_seed.is_some();
        if hand_drawn {
            for decl in super::link_style_text(fc, e) {
                style.push(';');
                style.push_str(decl);
            }
        } else if !animated {
            let dash = if e.stroke == Stroke::Dotted {
                let pairs = ((len - os - oe) / 4.0).floor().max(0.0) as usize;
                format!("0 {} {} {}", js(os), vec!["2 2"; pairs].join(" "), js(oe))
            } else {
                format!("0 {} {} {}", js(os), js(len - os - oe), js(oe))
            };
            let _ = write!(style, "stroke-dasharray: {dash}; stroke-dashoffset: 0;");
        }
        if !hand_drawn {
            style.push_str(&super::link_path_style(fc, e));
        }
        let head = format!(
            r#"{hd_head}id="{id}-{}" class="edge-thickness-{thickness} edge-pattern-{pattern}{}{link_class}{animation_class}""#,
            esc(&e.id),
            if hand_drawn { " transition" } else { "" },
        );
        let mut tail = format!(
            r#" data-edge="true" data-et="edge" data-id="{}" data-points="{}" data-look="{}""#,
            esc(&e.id),
            base64(
                match routed {
                    Some(r) => crate::layered::route_path::points_json(&r.route),
                    None => points_json(line),
                }
                .as_bytes()
            ),
            if hand_drawn { "handDrawn" } else { "neo" },
        );
        // `addEdgeMarkers`: the first `stroke:` of the path style colors
        // a clone of the marker. The hand-drawn look passes the whole
        // declaration.
        let hd_stroke = super::link_style_text(fc, e)
            .into_iter()
            .find(|d| d.starts_with("stroke:"));
        let stroke_color = if hand_drawn {
            hd_stroke.filter(|c| !c.trim().is_empty())
        } else {
            style
                .find("stroke:")
                .map(|i| &style[i + 7..])
                .map(|rest| rest.split(';').next().unwrap_or_default())
                .filter(|c| !c.is_empty() && !c.trim().is_empty())
        };
        for (arrow, end, attr) in [(e.start, false, "start"), (e.end, true, "end")] {
            let Some(m) = marker_name(arrow, end) else {
                continue;
            };
            let m = if animated || hand_drawn {
                m.trim_end_matches("-margin")
            } else {
                m
            };
            match stroke_color {
                Some(c) => {
                    let color_id: String = c
                        .chars()
                        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
                        .collect();
                    let marker = format!("{m}_{color_id}");
                    if !colored_markers.iter().any(|(n, _)| *n == marker) {
                        let svg = colored_marker(&id, m, &marker, c, arrow == Arrow::Point);
                        colored_markers.push((marker.clone(), svg));
                    }
                    let _ = write!(tail, r#" marker-{attr}="url(#{id}_flowchart-v2-{marker})""#);
                }
                None => {
                    let _ = write!(tail, r#" marker-{attr}="url(#{id}_flowchart-v2-{m})""#);
                }
            }
        }
        paths.push((k, d, head, style, tail));
    }
    if let Some(pl) = &placement {
        apply_line_hops(&pl.data, fc, &polylines, &mut paths, grid);
    }
    if !hd_bounds.is_empty() {
        // `getBBox`: each group unites its children's boxes in turn, then
        // the root its groups (frames, links, labels, nodes).
        let unite = |boxes: &[(f64, f64, f64, f64)]| {
            boxes
                .iter()
                .map(|&b| crate::rough::RectF::from_f64(b))
                .reduce(crate::rough::RectF::union)
        };
        let exact = (title.is_none() && pl_boxes.is_some())
            .then(|| {
                let (labels, nodes) = pl_boxes.unwrap_or_default();
                [
                    unite(&hd_bounds[..hd_frames]),
                    unite(&hd_bounds[hd_frames..]),
                    labels,
                    nodes,
                ]
                .into_iter()
                .flatten()
                .reduce(crate::rough::RectF::union)
            })
            .flatten();
        let (mut x1, mut y1) = (x1, y1);
        let f = |v: f64| f64::from(v as f32);
        for (bx, by, bw, bh) in hd_bounds {
            x0 = x0.min(bx);
            y0 = y0.min(by);
            x1 = x1.max(f(bx + bw));
            y1 = y1.max(f(by + bh));
        }
        if let Some(r) = exact {
            (x0, y0) = (f64::from(r.x), f64::from(r.y));
        }
        out.replace_range(..header_len, &header(x0, y0, x1, y1, exact));
    }
    let mut path_svg = vec![String::new(); fc.edges.len()];
    let path_order: Vec<usize> = paths.iter().map(|p| p.0).collect();
    for (k, d, head, style, tail) in &paths {
        let _ = write!(
            path_svg[*k],
            r#"<path d="{d}" {head} style="{}"{tail}></path>"#,
            esc(style)
        );
    }
    let mut label_svg = vec![String::new(); fc.edges.len()];
    // grid: the label helper nodes, painted after the nodes.
    let mut label_nodes_svg = String::new();
    // The laid-out edge of each flowchart edge: none where a collapsed
    // subgraph hides it.
    let mut laid_out = 0;
    let data_edge: Vec<Option<usize>> = fc
        .edges
        .iter()
        .map(|e| {
            collapse.edge(fc, e)?;
            laid_out += 1;
            Some(laid_out - 1)
        })
        .collect();
    for (k, e) in edge_order.iter().map(|&k| (k, &fc.edges[k])) {
        if grid {
            if let (Some(l), Some(c), Some(pl)) = (&edge_labels[k], label_centers[k], &placement) {
                let helper = data_edge[k]
                    .and_then(|i| pl.data.edges.get(i))
                    .and_then(|e| e.label_node_id.as_deref());
                if let Some(t) = &l.svg {
                    let _ = write!(
                        label_nodes_svg,
                        r#"<g class="label edgeLabel" id="{}" transform="translate({}, {})"><rect width="0.1" height="0.1"></rect><g class="label" transform="translate({}, {})"><rect></rect>{}</g></g>"#,
                        esc(helper.unwrap_or_default()),
                        js(c.x),
                        js(c.y),
                        js(-(l.width / 2.0) - t.bbox.x),
                        js(-(l.height / 2.0) - t.bbox.y),
                        svg_text_group(t, false, r#" style="stroke: none""#, "")
                    );
                    continue;
                }
                let _ = write!(
                    label_nodes_svg,
                    r#"<g class="label edgeLabel" id="{}" transform="translate({}, {})"><rect width="0.1" height="0.1"></rect><g class="label" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
                    esc(helper.unwrap_or_default()),
                    js(c.x),
                    js(c.y),
                    js(-l.width / 2.0),
                    js(-l.height / 2.0),
                    js(l.width),
                    js(l.height),
                    label_div(l, Some(NODE_WRAP), 0.0, "", "nodeLabel")
                );
            }
            let _ = e;
            continue;
        }
        let out = &mut label_svg[k];
        if dagre.is_some() && polylines[k].is_some() && edge_labels[k].is_none() {
            // The dagre renderer inserts every link's label, empty or not.
            if !html {
                // `createText` returns the bare `<text>` of an empty label
                // and leaves its group, with the background, behind.
                let _ = write!(
                    out,
                    r#"<g class="edgeLabel"><g class="label" data-id="{}" transform="translate(0, 0)"><text y="-10.1" text-anchor="middle"><tspan class="text-outer-tspan row" x="0" y="-0.1em" dy="1.1em" text-anchor="middle"></tspan></text></g></g><g><rect class="background" style="stroke: none"></rect></g>"#,
                    esc(&e.id)
                );
                continue;
            }
            let (_, label_style) = split_styles(&edge_style_props(fc, e));
            let _ = write!(
                out,
                r#"<g class="edgeLabel"><g class="label" data-id="{}" transform="translate(0, 0)"><foreignObject width="0" height="0">{}</foreignObject></g></g>"#,
                esc(&e.id),
                label_div_styled(
                    &Label::default(),
                    Some(EDGE_WRAP),
                    0.0,
                    "labelBkg",
                    "edgeLabel",
                    &label_style
                )
            );
            continue;
        }
        let (Some(l), Some(c)) = (&edge_labels[k], label_centers[k]) else {
            continue;
        };
        if polylines[k].is_none() {
            continue;
        }
        let (cx, cy) = (c.x, c.y);
        if let Some(t) = &l.svg {
            let b = t.bbox;
            let (_, label_style) = split_styles(&edge_style_props(fc, e));
            let rect_style = strip_decls(
                &strip_decls(&strip_decls(&label_style, "stroke:"), "stroke-width:"),
                "fill:",
            )
            .replace("background:", "fill:");
            let text_style = strip_decls(
                &strip_decls(&strip_decls(&label_style, "stroke:"), "stroke-width:"),
                "fill:",
            )
            .replace("color:", "fill:");
            let _ = write!(
                out,
                r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{}" transform="translate({}, {})">{}</g></g>"#,
                crate::dom::js_num(cx),
                crate::dom::js_num(cy),
                esc(&e.id),
                crate::dom::js_num(-(b.x + b.w / 2.0)),
                crate::dom::js_num(-(b.y + b.h / 2.0)),
                svg_text_group(
                    t,
                    true,
                    &format!(
                        r#" style="{}" x="{}" y="{}" width="{}" height="{}""#,
                        esc(&rect_style),
                        crate::dom::js_num(b.x - 2.0),
                        crate::dom::js_num(b.y - 2.0),
                        crate::dom::js_num(b.w + 4.0),
                        crate::dom::js_num(b.h + 4.0)
                    ),
                    &text_style
                )
            );
            continue;
        }
        let (cx, cy) = (c.x, c.y);
        let (_, label_style) = split_styles(&edge_style_props(fc, e));
        let _ = write!(
            out,
            r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{}" transform="translate({}, {})"><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
            js(cx),
            js(cy),
            esc(&e.id),
            js(-l.width / 2.0),
            js(-l.height / 2.0),
            js(l.width),
            js(l.height),
            // Only node labels take the markdown class.
            label_div_styled(
                l,
                Some(EDGE_WRAP),
                0.0,
                "labelBkg",
                "edgeLabel",
                &label_style
            )
            .replacen("edgeLabel markdown-node-label", "edgeLabel", 1)
        );
    }
    let mut node_svg = vec![String::new(); fc.nodes.len() + fc.subgraphs.len()];
    let min_width = min_node_width(fc);
    for (i, n) in fc.nodes.iter().enumerate() {
        if placement.as_ref().is_some_and(|pl| pl.nodes[i].is_none()) {
            continue;
        }
        write_node(
            &mut node_svg[i],
            &id,
            n,
            &shapes[i],
            &node_labels[i],
            &node_styles[i].1,
            node_centers[i],
            min_width,
        );
    }
    for (s, g) in groups.iter().enumerate() {
        let (Some(g), Some(c)) = (
            g,
            placement
                .as_ref()
                .and_then(|pl| pl.group_nodes.get(s).copied().flatten()),
        ) else {
            continue;
        };
        write_group_node(
            &mut node_svg[fc.nodes.len() + s],
            &id,
            g,
            c,
            theme,
            declared[s],
        );
    }
    let parts = Parts {
        clusters: &cluster_svg,
        paths: &path_svg,
        labels: &label_svg,
        nodes: &node_svg,
    };
    match placement.as_ref().and_then(|pl| pl.dagre_root.as_ref()) {
        Some((root, _)) => {
            out.push_str(r#"<g class="root">"#);
            parts.emit_root(&mut out, root);
            out.push_str("</g>");
        }
        None => {
            out.push_str(r#"<g class="root"><g class="clusters">"#);
            for &s in &draw {
                out.push_str(&cluster_svg[s]);
            }
            out.push_str(if dagre.is_some() {
                r#"</g><g class="edgePaths">"#
            } else {
                r#"</g><g class="edges edgePaths">"#
            });
            for &k in &path_order {
                out.push_str(&path_svg[k]);
            }
            out.push_str(r#"</g><g class="edgeLabels">"#);
            for &k in &edge_order {
                out.push_str(&label_svg[k]);
            }
            out.push_str(r#"</g><g class="nodes">"#);
            if let Some(pl) = &placement {
                for s in (0..fc.subgraphs.len()).rev() {
                    let (Some(c), Some(l)) = (pl.collapsed[s], &collapsed_labels[s]) else {
                        continue;
                    };
                    write_collapsed(
                        &mut out,
                        &id,
                        fc,
                        s,
                        l,
                        c,
                        theme,
                        declared[s],
                        collapsed_rough[s].as_ref().map(|r| r.0.as_str()),
                    );
                }
            }
            for n in &node_svg {
                out.push_str(n);
            }
            out.push_str(&label_nodes_svg);
            out.push_str("</g></g>");
        }
    }
    for (_, svg) in &colored_markers {
        out.push_str(svg);
    }
    out.push_str("</g>");
    // `insertLookDefs`: the shadow is tinted against the background.
    let flood = if theme.name.contains("dark") {
        "#FFFFFF"
    } else {
        "#000000"
    };
    let _ = write!(
        out,
        r##"<defs><filter id="{id}-drop-shadow" height="130%" width="130%"><feDropShadow dx="4" dy="4" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs><defs><filter id="{id}-drop-shadow-small" height="150%" width="150%"><feDropShadow dx="2" dy="2" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs>"##
    );
    if theme.get("useGradient").truthy() {
        let _ = write!(
            out,
            r#"<linearGradient id="{id}-gradient" gradientUnits="objectBoundingBox" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="{}" stop-opacity="1"></stop><stop offset="100%" stop-color="{}" stop-opacity="1"></stop></linearGradient>"#,
            esc(&theme.s("gradientStart")),
            esc(&theme.s("gradientStop"))
        );
    }
    if let Some(t) = title {
        let _ = write!(
            out,
            r#"<text text-anchor="middle" x="{}" y="-25" class="flowchartTitleText">{}</text>"#,
            js(title_x),
            {
                // A text node: quotes stay as they are.
                let mut text = String::new();
                crate::dom::escape_text(t, &mut text);
                text
            }
        );
    }
    out.push_str("</svg>");
    out
}

/// The SVG of each cluster, link path, link label and node.
struct Parts<'a> {
    clusters: &'a [String],
    paths: &'a [String],
    labels: &'a [String],
    nodes: &'a [String],
}

impl Parts<'_> {
    /// The groups of one dagre `<g class="root">`, nested roots included.
    fn emit_root(&self, out: &mut String, root: &crate::dagre::mermaid::DagreRoot) {
        use crate::dagre::mermaid::DagreItem;
        out.push_str(r#"<g class="clusters">"#);
        for &s in &root.clusters {
            out.push_str(&self.clusters[s]);
        }
        out.push_str(r#"</g><g class="edgePaths">"#);
        for &k in &root.edges {
            out.push_str(&self.paths[k]);
        }
        out.push_str(r#"</g><g class="edgeLabels">"#);
        for &k in &root.edges {
            out.push_str(&self.labels[k]);
        }
        out.push_str(r#"</g><g class="nodes">"#);
        for item in &root.items {
            match item {
                DagreItem::Node(i) => out.push_str(&self.nodes[*i]),
                DagreItem::Root(r) => {
                    let _ = write!(
                        out,
                        r#"<g class="root" transform="translate({}, {})">"#,
                        js(r.translate.0),
                        js(r.translate.1)
                    );
                    self.emit_root(out, r);
                    out.push_str("</g>");
                }
            }
        }
        out.push_str("</g>");
    }
}

/// An empty subgraph's node: [`write_node`]'s markup for the group's `rect`,
/// with the group's id (no `domId`), its classes without `default` and its
/// color slot (`stampColorSlot` in `squareRect`).
fn write_group_node(
    out: &mut String,
    id: &str,
    g: &GroupNode,
    c: Point,
    theme: &crate::theme::Theme,
    declared: usize,
) {
    let mut svg = String::new();
    write_node(
        &mut svg,
        id,
        &g.node,
        &g.shape,
        &g.label,
        &g.label_style,
        c,
        0.0,
    );
    let classes: String = g
        .node
        .classes
        .iter()
        .map(|c| format!(" {}", esc(c)))
        .collect();
    let head = format!(
        r#"<g class="node default{classes}" id="{id}-flowchart-{}-0" data-look="neo""#,
        esc(&g.node.id)
    );
    let color = if matches!(theme.name.as_str(), "redux-color" | "redux-dark-color") {
        format!(r#" data-color-id="color-{}""#, declared % CLUSTER_COLORS)
    } else {
        String::new()
    };
    let new_head = format!(
        r#"<g class="node{classes}" id="{id}-{}"{color} data-look="neo""#,
        esc(&g.node.id)
    );
    match svg.strip_prefix(head.as_str()) {
        Some(rest) => {
            out.push_str(&new_head);
            out.push_str(rest);
        }
        None => out.push_str(&svg),
    }
}

/// Subgraph indices in the order their `subgraph` lines appear. Subgraphs
/// are stored in closing order, where a parent follows its children.
pub(crate) fn declaration_order(fc: &Flowchart) -> Vec<usize> {
    // Opening order is a pre-order walk of the tree, children by closing order.
    let mut out = vec![0; fc.subgraphs.len()];
    let mut next = 0;
    fn visit(fc: &Flowchart, s: usize, next: &mut usize, out: &mut [usize]) {
        out[s] = *next;
        *next += 1;
        for c in (0..fc.subgraphs.len()).filter(|&c| fc.subgraphs[c].parent == Some(s)) {
            visit(fc, c, next, out);
        }
    }
    for s in (0..fc.subgraphs.len()).filter(|&s| fc.subgraphs[s].parent.is_none()) {
        visit(fc, s, &mut next, &mut out);
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_node(
    out: &mut String,
    id: &str,
    n: &Node,
    shape: &Shape,
    label: &Label,
    label_style: &str,
    c: Point,
    min_width: f64,
) {
    let classes: String = n.classes.iter().map(|c| format!(" {}", esc(c))).collect();
    // `insertNode`: a linked node's shape goes in an `<a>`, which then takes
    // the node's look and position; the tooltip is a `title` attribute.
    let transform = format!("translate({}, {})", js(c.x), js(c.y));
    let title = n
        .tooltip
        .as_ref()
        .map(|t| format!(r#" title="{}""#, esc(t)))
        .unwrap_or_default();
    let linked = n.link.is_some();
    if let Some((head, tail)) = shape.svg.split_once('\u{4}') {
        // `icon.ts`: `labelHelper`'s group, with a background label.
        let _ = write!(
            out,
            r#"<g class="icon-shape default" id="{id}-flowchart-{}-{}" data-look="neo"{title} transform="{transform}">{head}<g class="label" style="{}" transform="translate({},{})"><rect></rect><foreignObject width="{}" height="{}">{}</foreignObject></g>{tail}</g>"#,
            esc(&n.id),
            n.dom_index,
            esc(label_style),
            js(shape.label_dx),
            js(shape.label_dy),
            js(label.width),
            js(label.height),
            label_div_styled(
                label,
                Some(NODE_WRAP),
                0.0,
                "labelBkg",
                "nodeLabel",
                label_style
            )
        );
        return;
    }
    // The hand-drawn look's shapes carry the size they are drawn at.
    let (node_class, look) = if shape.draw.is_some() {
        ("rough-node", "handDrawn")
    } else {
        ("node", "neo")
    };
    if linked {
        // DOMPurify drops `target` and the URLs it does not allow.
        out.push_str("<a");
        if let Some(url) = n
            .link
            .as_deref()
            .and_then(super::format_url)
            .filter(|u| crate::purify::uri_allowed(u))
        {
            let _ = write!(out, r#" xlink:href="{}""#, esc(&url));
        }
        let _ = write!(
            out,
            r#" data-look="{look}" transform="{transform}"><g class="{node_class} default{classes}" id="{id}-flowchart-{}-{}"{title}>"#,
            esc(&n.id),
            n.dom_index,
        );
    } else {
        let _ = write!(
            out,
            r#"<g class="{node_class} default{classes}" id="{id}-flowchart-{}-{}" data-look="{look}"{title} transform="{transform}">"#,
            esc(&n.id),
            n.dom_index,
        );
    }
    // A shape that places its label itself appends the label's transform.
    let (svg, label_at) = match shape.svg.split_once('\u{2}') {
        Some((svg, at)) => (svg, Some(at)),
        None => (shape.svg.as_str(), None),
    };
    if svg.contains('\u{1}') {
        out.push_str(&svg.replace('\u{1}', id));
    } else {
        out.push_str(svg);
    }
    let label_at = |dx: f64, dy: f64| match label_at {
        Some(at) => at.to_string(),
        None => format!("translate({}, {})", js(dx), js(dy)),
    };
    let unlabeled = matches!(
        n.shape,
        NodeShape::SmallCircle | NodeShape::FramedCircle | NodeShape::FilledCircle
    ) && shape.draw.is_none()
        && shape.w < 15.0;
    if matches!(
        n.shape,
        NodeShape::Choice | NodeShape::Fork | NodeShape::Bolt | NodeShape::Anchor
    ) || unlabeled
        || (n.shape == NodeShape::CrossedCircle && shape.draw.is_none())
    {
        out.push_str("</g>");
        if linked {
            out.push_str("</a>");
        }
        return;
    }
    // `note.ts` classes its label `noteLabel` too.
    let label_class = if n.shape == NodeShape::Note {
        "label noteLabel"
    } else {
        "label"
    };
    if let Some(t) = &label.svg {
        let _ = write!(
            out,
            r#"<g class="{label_class}" style="{}" transform="{}"><rect></rect>{}</g></g>"#,
            esc(label_style),
            label_at(shape.label_dx, shape.label_dy - label.height / 2.0),
            svg_text_group(
                t,
                false,
                r#" style="stroke: none""#,
                &node_text_style(label_style)
            )
        );
        if linked {
            out.push_str("</a>");
        }
        return;
    }
    // `addHtmlSpan` widens a label narrower than `flowchart.minNodeWidth`.
    let min = if label.width > 0.0
        && label.width <= min_width
        && !matches!(n.shape, NodeShape::Circle | NodeShape::DoubleCircle)
    {
        min_width
    } else {
        0.0
    };
    let _ = write!(
        out,
        r#"<g class="{label_class}" style="{}" transform="{}"><rect></rect><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
        esc(label_style),
        label_at(
            shape.label_dx - label.width / 2.0,
            shape.label_dy - label.height / 2.0
        ),
        js(label.width),
        js(label.height),
        label_div_styled(label, Some(NODE_WRAP), min, "", "nodeLabel", label_style)
    );
    if linked {
        out.push_str("</a>");
    }
}

/// The ELK `LayoutData` of a flowchart, as [`render`] builds it.
#[cfg(test)]
pub(crate) fn elk_layout_data(fc: &Flowchart) -> Option<crate::elk::mermaid::LayoutData> {
    let algorithm = super::elk_layout::elk_algorithm(fc)?;
    let theme = crate::theme::Theme::resolve(&fc.config, "flowchart");
    let previous = set_font(&theme, &fc.config);
    let m = measure(fc);
    let collapse = super::elk_layout::Collapse::new(fc);
    let collapsed_sizes: Vec<Option<(f64, f64)>> = fc
        .subgraphs
        .iter()
        .enumerate()
        .map(|(s, sg)| {
            collapse.is_node(s).then(|| {
                let l = build_label(&sg.title, sg.label_type, NODE_WRAP, 0.0);
                ((l.width + 16.0).max(80.0), l.height + 8.0 + 20.0 + 16.0)
            })
        })
        .collect();
    let data = super::elk_layout::layout_data(
        fc,
        algorithm,
        &m.shapes,
        node_outlines(fc, &m.node_labels, &m.shapes),
        &m.edge_labels,
        &measured_cluster_labels(fc, &m.cluster_labels),
        &collapsed_sizes,
    );
    FONT.with(|f| f.set(previous));
    Some(data)
}

pub(crate) fn node_outlines(
    fc: &Flowchart,
    labels: &[Label],
    shapes: &[Shape],
) -> Vec<crate::elk::mermaid::Outline> {
    let padding = node_padding(fc);
    fc.nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if is_icon(n) && shapes[i].svg.contains('\u{4}') {
                return icon_outline(n, &labels[i], &shapes[i]);
            }
            super::neo_shapes::outline(n.shape, &labels[i], &shapes[i], padding)
                .unwrap_or_else(|| super::elk_layout::outline(n.shape, &labels[i], &shapes[i]))
        })
        .collect()
}

/// `node.padding`: `flowchart.padding`.
fn node_padding(fc: &Flowchart) -> f64 {
    fc.config
        .lookup("flowchart", "padding")
        .and_then(|v| v.as_f64())
        .unwrap_or(15.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_sizes_match_chromium() {
        let l = build_label("Get money", LabelType::Text, EDGE_WRAP, 0.0);
        assert_eq!((l.width, l.height), (68.484375, 21.0));
        let l = build_label("Christmas", LabelType::Text, NODE_WRAP, NODE_WRAP);
        assert_eq!(l.width, 120.0);
        let l = build_label(
            "This is a very long label that needs wrapping",
            LabelType::Text,
            NODE_WRAP,
            NODE_WRAP,
        );
        assert_eq!((l.width, l.height, l.wrapped), (120.0, 63.0, true));
        let l = build_label(
            "a very long edge label that will need to be wrapped somewhere",
            LabelType::Text,
            EDGE_WRAP,
            0.0,
        );
        assert_eq!((l.width, l.height), (200.0, 63.0));
    }

    #[test]
    fn labels_keep_inline_markup_only() {
        let l = build_label(
            "<b>bold</b> <script>x</script>\nfa:fa-car Car",
            LabelType::Text,
            NODE_WRAP,
            0.0,
        );
        assert_eq!(
            l.html,
            r#"<b>bold</b> &lt;script&gt;x&lt;/script&gt;<br><i class="fa fa-car"></i> Car"#
        );
        let l = build_label("**md** *it*", LabelType::Markdown, NODE_WRAP, 0.0);
        assert_eq!(l.html, "<strong>md</strong> <em>it</em>");
    }

    #[test]
    fn overlapping_inline_markup_stays_nested() {
        let html = |text, ty| build_label(text, ty, NODE_WRAP, 0.0).html;
        assert_eq!(
            html("<b><i>both</b> later</i>", LabelType::Text),
            "<b><i>both</i></b> later"
        );
        assert_eq!(
            html("*first **both***", LabelType::Markdown),
            "<em>first <strong>both</strong></em>"
        );
        assert_eq!(
            html("**bold _both** italic_", LabelType::Markdown),
            "<strong>bold <em>both</em></strong><em> italic</em>"
        );
    }

    #[test]
    fn shapes_match_mermaid_sizes() {
        let label = build_label("Rect", LabelType::Text, NODE_WRAP, NODE_WRAP);
        let size = |k| {
            let s = shape(k, &label, "");
            (s.w, s.h)
        };
        assert_eq!(size(NodeShape::Rect), (152.0, 45.0));
        assert_eq!(size(NodeShape::Rounded), (150.0, 51.0));
        assert_eq!(size(NodeShape::Diamond), (171.0, 171.0));
        assert_eq!(size(NodeShape::Hexagon), (204.0, 91.0));
        assert_eq!(size(NodeShape::Subroutine), (164.0, 33.0));
        let s = shape(NodeShape::Stadium, &label, "");
        assert!((s.w - 171.25).abs() < 1e-9 && s.h == 45.0);
    }

    #[test]
    fn base64_and_numbers() {
        assert_eq!(base64(b"[{\"x\":1}]"), "W3sieCI6MX1d");
        assert_eq!(js(88.0).to_string(), "88");
        assert_eq!(js(-0.0).to_string(), "0");
        assert_eq!(css_color("#f96"), "rgb(255, 153, 102)");
    }
}
