//! Requirement diagrams, drawn the way Mermaid 12.3's unified renderer does:
//! `requirementRenderer.ts` hands `requirementDb.getData()` to
//! `rendering-util/render.ts`, which inserts the markers, measures every
//! `requirementBox` node and edge label, lays the graph out (ELK by default)
//! and paints the edges; `setupViewPortForSVG` then sizes the SVG.
//!
//! The DOM follows Mermaid element by element and attribute by attribute.
//! Node outlines are rough.js shapes (roughness 0 outside the hand-drawn
//! look), drawn with the port in `crate::rough`.

use crate::browser_math::{BrowserMath, BrowserMath32, BrowserMath64};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::elk::mermaid::line_hops::apply_elk_line_jumps;
use crate::elk::mermaid::line_jump::{rewrite_dasharray_style, RenderedEdgePath};
use crate::elk::mermaid::{
    self, prepare_layout, EdgeRender, ElkConfig, LayoutData, OptValue, Outline, P,
};
use crate::elk::mermaid::{Edge as ElkEdge, Node as ElkNode};
use crate::elk::{self, End, GEdge, GNode, Geometry, Rect};
use crate::flowchart::path_length::blink_number;
use crate::flowchart::Direction;
use crate::layered::route_path::RoutedEdge;
use crate::layout::{self, LayoutConfig, LayoutEdge, LayoutNode, Point};
use crate::rough;
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::text::{arial_width, layout_units, svg_text_height, svg_text_width, FontStyle, SvgFont};
use crate::theme::{Theme, V};
use crate::RenderOptions;

use super::{NodeStyle, RelationshipType, Requirement};

/// `requirementBox`: padding around the labels and gap below the name.
const PADDING: f64 = 20.0;
const GAP: f64 = 20.0;
/// `setupViewPortForSVG` padding.
const VIEW_PADDING: f64 = 8.0;

/// Mermaid's `requirement/styles.js`, without the color palette rules that
/// `genColor` prepends.
const STYLES: &str = r#"
  marker {
    fill: ${options.relationColor};
    stroke: ${options.relationColor};
  }

  marker.cross {
    stroke: ${options.lineColor};
  }

  svg {
    font-family: ${options.fontFamily};
    font-size: ${options.fontSize};
  }

  .reqBox {
    fill: ${options.requirementBackground};
    fill-opacity: 1.0;
    stroke: ${options.requirementBorderColor};
    stroke-width: ${options.requirementBorderSize};
  }

  .reqTitle, .reqLabel{
    fill:  ${options.requirementTextColor};
  }
  .reqLabelBox {
    fill: ${options.relationLabelBackground};
    fill-opacity: 1.0;
  }

  .req-title-line {
    stroke: ${options.requirementBorderColor};
    stroke-width: ${options.requirementBorderSize};
  }
  .relationshipLine {
    stroke: ${options.relationColor};
    stroke-width: ${look === 'neo' ? options.strokeWidth : '1px'};
  }
  .relationshipLabel {
    fill: ${options.relationLabelColor};
  }
    .edgeLabel {
    background-color: ${options.edgeLabelBackground};
  }
  .edgeLabel .label rect {
    fill: ${options.edgeLabelBackground};
  }
  .edgeLabel .label text {
    fill: ${options.relationLabelColor};
  }
  .divider {
    stroke: ${options.nodeBorder};
    stroke-width: 1;
  }
  .label {
    font-family: ${options.fontFamily};
    color: ${options.nodeTextColor || options.textColor};
  }
  .label text,span {
    fill: ${options.nodeTextColor || options.textColor};
    color: ${options.nodeTextColor || options.textColor};
  }
  .labelBkg {
    background-color: ${requirementEdgeLabelBackground ?? options.edgeLabelBackground};
  }

"#;

/// One rule pair of `genColor`.
const COLOR_RULES: &str = r#"

    [data-look="${look}"][data-color-id="color-${i}"].node path {
    stroke: ${borderColor};
    ${fill}
    }

    [data-look="${look}"][data-color-id="color-${i}"].node  rect {
    stroke: ${borderColor};
    ${fill}
     }
    "#;

fn palette(theme: &Theme, name: &str) -> Vec<String> {
    match theme.get(name) {
        V::Arr(items) => items.iter().map(V::to_js_string).collect(),
        _ => Vec::new(),
    }
}

fn diagram_css(theme: &Theme, o: &StyleOptions, look: &str) -> String {
    let border = palette(theme, "borderColorArray");
    let bkg = palette(theme, "bkgColorArray");
    let mut colors = String::new();
    let color_theme = matches!(theme.name.as_str(), "redux-color" | "redux-dark-color");
    if color_theme && !border.is_empty() {
        let safe_look = if !look.is_empty()
            && look
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            look
        } else {
            "classic"
        };
        for (i, border_color) in border.iter().enumerate() {
            let fill_decl = if bkg.is_empty() {
                String::new()
            } else {
                format!("fill: {};", bkg[i % bkg.len()])
            };
            colors.push_str(&crate::styles::fill_with(COLOR_RULES, &mut |e| match e {
                "look" => safe_look.to_string(),
                "i" => i.to_string(),
                "borderColor" => border_color.clone(),
                "fill" => fill_decl.clone(),
                e => panic!("requirement color rule {e}"),
            }));
        }
    }
    let rules = fill(STYLES, o, &mut |e| match e {
        "look === 'neo' ? options.strokeWidth : '1px'" => {
            if look == "neo" {
                theme.s("strokeWidth")
            } else {
                "1px".into()
            }
        }
        "options.nodeTextColor || options.textColor" => {
            let v = theme.get("nodeTextColor");
            if v.truthy() {
                v.to_js_string()
            } else {
                theme.s("textColor")
            }
        }
        "requirementEdgeLabelBackground ?? options.edgeLabelBackground" => {
            let v = theme.get("requirementEdgeLabelBackground");
            if v.is_nullish() {
                theme.s("edgeLabelBackground")
            } else {
                v.to_js_string()
            }
        }
        e => panic!("requirement style {e}"),
    });
    format!("\n  {colors}{rules}")
}

// ---------------------------------------------------------------------------
// Styles

/// Mermaid's `styles2Map`: keys in first-seen order, last value wins.
fn styles_map(styles: &[String]) -> Vec<(String, String)> {
    let mut map: Vec<(String, String)> = Vec::new();
    // Values that could load content or break out of the attribute are
    // dropped.
    let safe = |s: &&String| {
        s.split(':')
            .nth(1)
            .is_none_or(|v| crate::svg::safe_css_value(v).is_some())
    };
    for style in styles.iter().filter(safe) {
        let mut parts = style.split(':');
        let key = parts.next().unwrap_or("").trim().to_string();
        let value = parts.next().map(|v| v.trim().to_string());
        let value = value.unwrap_or_else(|| "undefined".into());
        match map.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => map.push((key, value)),
        }
    }
    map
}

fn is_label_style(key: &str) -> bool {
    matches!(
        key,
        "color"
            | "font-size"
            | "font-family"
            | "font-weight"
            | "font-style"
            | "text-decoration"
            | "text-align"
            | "text-transform"
            | "line-height"
            | "letter-spacing"
            | "word-spacing"
            | "text-shadow"
            | "text-overflow"
            | "white-space"
            | "word-wrap"
            | "word-break"
            | "overflow-wrap"
            | "hyphens"
    )
}

/// Mermaid's `styles2String`: label and node styles.
fn styles_to_string(map: &[(String, String)]) -> (String, String) {
    let mut label = Vec::new();
    let mut node = Vec::new();
    for (k, v) in map {
        let decl = format!("{k}:{v} !important");
        if is_label_style(k) {
            label.push(decl);
        } else {
            node.push(decl);
        }
    }
    (label.join(";"), node.join(";"))
}

/// An inline style as Chromium's CSS object model serializes it once set
/// with `style="..."`: declarations parsed, the last of each property kept,
/// normal ones before `!important` ones, hex colors as `rgb()`.
fn cssom_declarations(style: &str) -> Vec<(String, String, bool)> {
    let mut decls: Vec<(String, String, bool)> = Vec::new();
    for raw in style.split(';') {
        let Some((k, v)) = raw.split_once(':') else {
            continue;
        };
        let k = k.trim().to_ascii_lowercase();
        let mut v = v.trim().to_string();
        if k.is_empty() || v.is_empty() {
            continue;
        }
        let important = match v.to_ascii_lowercase().rfind("!important") {
            Some(i) if v[i..].trim().len() == "!important".len() => {
                v.truncate(i);
                v = v.trim().to_string();
                true
            }
            _ => false,
        };
        if v.is_empty() {
            continue;
        }
        let v = if v.starts_with('#') {
            crate::dom::normalize_color(&v).unwrap_or(v)
        } else {
            v
        };
        decls.push((k, v, important));
    }
    // Important declarations win over normal ones of the same property.
    let mut out: Vec<(String, String, bool)> = Vec::new();
    for important in [false, true] {
        let mut kept: Vec<(String, String, bool)> = Vec::new();
        for (i, d) in decls.iter().enumerate() {
            if d.2 != important {
                continue;
            }
            let later = decls[i + 1..]
                .iter()
                .any(|e| e.0 == d.0 && (e.2 == important || (!important && e.2)));
            let overridden = !important && decls.iter().any(|e| e.0 == d.0 && e.2);
            if !later && !overridden {
                kept.push(d.clone());
            }
        }
        out.extend(kept);
    }
    out
}

fn css_text(decls: &[(String, String, bool)]) -> String {
    decls
        .iter()
        .map(|(k, v, imp)| {
            if *imp {
                format!("{k}: {v} !important;")
            } else {
                format!("{k}: {v};")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------------------
// Text

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Normal,
    Strong,
    Em,
}

/// Inline markdown runs of one line (the subset of `marked` the labels use).
fn markdown_runs(text: &str) -> Vec<(String, Kind)> {
    fn parse(s: &[char], kind: Kind, out: &mut Vec<(String, Kind)>) {
        let mut buf = String::new();
        let mut i = 0;
        while i < s.len() {
            let c = s[i];
            if c == '\\' && i + 1 < s.len() && s[i + 1].is_ascii_punctuation() {
                buf.push(s[i + 1]);
                i += 2;
                continue;
            }
            if c == '*' || c == '_' {
                let double = i + 1 < s.len() && s[i + 1] == c;
                let len = if double { 2 } else { 1 };
                let left_ok = c == '*' || i == 0 || !(s[i - 1].is_alphanumeric());
                let next = s.get(i + len).copied();
                if left_ok && next.is_some_and(|n| !n.is_whitespace()) {
                    // Find the closing delimiter.
                    let mut j = i + len;
                    let mut found = None;
                    while j + len <= s.len() {
                        if s[j] == c
                            && (len == 1 || s.get(j + 1) == Some(&c))
                            && (len == 2 || s.get(j + 1) != Some(&c))
                            && j > i + len
                            && !s[j - 1].is_whitespace()
                            && (c == '*' || j + len >= s.len() || !s[j + len].is_alphanumeric())
                        {
                            found = Some(j);
                            break;
                        }
                        j += 1;
                    }
                    if let Some(j) = found {
                        if !buf.is_empty() {
                            out.push((std::mem::take(&mut buf), kind));
                        }
                        let inner_kind = if double { Kind::Strong } else { Kind::Em };
                        parse(&s[i + len..j], inner_kind, out);
                        i = j + len;
                        continue;
                    }
                }
            }
            buf.push(c);
            i += 1;
        }
        if !buf.is_empty() {
            out.push((buf, kind));
        }
    }
    let chars: Vec<char> = text.trim().chars().collect();
    let mut out = Vec::new();
    parse(&chars, Kind::Normal, &mut out);
    out
}

/// Decodes the HTML entities a label's text may carry, as `innerHTML` does.
fn decode_html(s: &str) -> String {
    let decoded = crate::source::decode_entity_markers(s);
    let mut out = String::new();
    let mut rest: &str = &decoded;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let end = tail.find(';').filter(|&e| e <= 32);
        let entity = end.map(|e| &tail[..e]);
        let c = entity.and_then(|e| {
            if let Some(num) = e.strip_prefix('#') {
                let v = match num.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => num.parse().ok(),
                };
                v.and_then(char::from_u32)
            } else {
                crate::source::named_entity(e)
            }
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &tail[e + 1..];
            }
            _ => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

fn escape_text(s: &str) -> String {
    let mut out = String::new();
    crate::dom::escape_text(s, &mut out);
    out
}

/// A label's content: inline runs of decoded text.
struct Content {
    lines: Vec<Vec<(String, Kind)>>,
}

/// A label's text as Mermaid shows it: line breaks split, HTML sanitized like
/// DOMPurify does and its tags dropped (bold and italic kept as markdown).
fn clean_label(raw: &str) -> String {
    let decoded = crate::source::decode_entity_markers(raw);
    let split = crate::text::split_breaks(&decoded).join("\n");
    let cleaned = crate::purify::sanitize(&split);
    let mut text = String::new();
    let mut rest = cleaned.as_str();
    while let Some(i) = rest.find('<') {
        text.push_str(&rest[..i]);
        let tag = &rest[i + 1..];
        match tag.split_once('>') {
            Some((name, tail))
                if name
                    .trim_start_matches('/')
                    .starts_with(|c: char| c.is_ascii_alphabetic()) =>
            {
                let name = name.split_whitespace().next().unwrap_or("");
                match name {
                    "i" | "/i" | "em" | "/em" => text.push('*'),
                    "b" | "/b" | "strong" | "/strong" => text.push_str("**"),
                    _ => {}
                }
                rest = tail;
            }
            _ => {
                text.push('<');
                rest = tag;
            }
        }
    }
    text.push_str(rest);
    text
}

impl Content {
    fn new(input: &str) -> Self {
        let lines = clean_label(input)
            .split('\n')
            .map(|line| {
                markdown_runs(line)
                    .into_iter()
                    .map(|(t, k)| (decode_html(&t), k))
                    .collect()
            })
            .collect();
        Self { lines }
    }

    fn line_count(&self) -> usize {
        self.lines.len().max(1)
    }

    /// `markdownToHTML`, as the span's `innerHTML` serializes it.
    fn html(&self) -> String {
        if self.lines.iter().all(Vec::is_empty) {
            return String::new();
        }
        let mut out = String::from("<p>");
        for (i, line) in self.lines.iter().enumerate() {
            if i > 0 {
                out.push_str("<br/>");
            }
            for (text, kind) in line {
                let t = escape_text(text);
                match kind {
                    Kind::Normal => out.push_str(&t),
                    Kind::Strong => out.push_str(&format!("<strong>{t}</strong>")),
                    Kind::Em => out.push_str(&format!("<em>{t}</em>")),
                }
            }
        }
        out.push_str("</p>");
        out
    }

    /// `markdownToLines`: the words of each line.
    fn words(&self) -> Vec<Vec<(String, Kind)>> {
        self.lines
            .iter()
            .map(|line| {
                let mut words = Vec::new();
                for (text, kind) in line {
                    for w in text.split(' ') {
                        if !w.is_empty() {
                            words.push((w.to_string(), *kind));
                        }
                    }
                }
                words
            })
            .collect()
    }

    fn width(&self, size: f64, bold: bool) -> f64 {
        self.lines
            .iter()
            .map(|line| {
                line.iter()
                    .map(|(t, k)| {
                        let style = match k {
                            Kind::Strong => FontStyle::Bold,
                            Kind::Em if !bold => FontStyle::Italic,
                            _ if bold => FontStyle::Bold,
                            _ => FontStyle::Regular,
                        };
                        // Each inline box is laid out in whole layout units.
                        layout_units(arial_width(t, size, style))
                    })
                    .sum::<f64>()
            })
            .fold(0.0, f64::max)
    }

    fn svg_width(&self, size: f64, bold: bool) -> f64 {
        self.words()
            .iter()
            .map(|words| svg_line_width(words, size, bold))
            .fold(0.0, f64::max)
    }
}

/// `getBBox().width` of an SVG text line: one tspan per word, each advanced
/// in whole layout units, glyph ink included.
fn svg_line_width(words: &[(String, Kind)], size: f64, bold: bool) -> f64 {
    let (mut x, mut right) = (0.0_f64, 0.0_f64);
    for (i, (w, kind)) in words.iter().cloned().enumerate() {
        let chunk = if i == 0 { w } else { format!(" {w}") };
        let style = match kind {
            Kind::Strong => FontStyle::Bold,
            _ if bold => FontStyle::Bold,
            Kind::Em => FontStyle::Italic,
            Kind::Normal => FontStyle::Regular,
        };
        let ink = match style {
            FontStyle::Regular => crate::text::arial_bbox_width(&chunk, size),
            FontStyle::Bold | FontStyle::Italic | FontStyle::BoldItalic => {
                styled_bbox_width(&chunk, size, style)
            }
        };
        right = right.max(x + ink);
        x += layout_units(arial_width(&chunk, size, style));
    }
    right.max(x)
}

/// `crate::text::arial_bbox_width` for Arial Bold or Italic.
fn styled_bbox_width(line: &str, size: f64, style: FontStyle) -> f64 {
    use crate::font_metrics as m;
    let (advances, kerning, extents) = match style {
        FontStyle::Italic => (
            &m::ITALIC_ADVANCE,
            &m::ITALIC_KERN[..],
            &super::ink::ITALIC_HEXTENT,
        ),
        _ => (
            &m::BOLD_ADVANCE,
            &m::BOLD_KERN[..],
            &super::ink::BOLD_HEXTENT,
        ),
    };
    let px = size / 2048.0;
    let (mut units, mut left, mut right) = (0.0_f64, 0.0_f64, 0.0_f64);
    let mut prev: Option<char> = None;
    for c in line.chars() {
        let code = c as u32;
        if let Some(p) = prev {
            if let (Ok(a), Ok(b)) = (u8::try_from(p as u32), u8::try_from(code)) {
                if let Ok(i) = kerning.binary_search_by(|k| (k.0, k.1).cmp(&(a, b))) {
                    units += f64::from(kerning[i].2);
                }
            }
        }
        let i = code.checked_sub(m::FIRST).map(|i| i as usize);
        let (advance, (x0, x1)) = match i.filter(|&i| i < advances.len()) {
            Some(i) => (f64::from(advances[i]), extents[i]),
            None if code >= 0x2E80 => (2048.0, (0, 0)),
            None => (1139.0, (0, 0)),
        };
        if x0 != x1 {
            let o = units * px;
            left = left.min(o + (f64::from(x0) * px).floor());
            right = right.max(o + (f64::from(x1) * px).ceil());
        }
        units += advance;
        prev = Some(c);
    }
    layout_units(units * px).max(right) - left
}

/// The text box `getBBox` gives an SVG label line: its top and height.
fn svg_text_box(size: f64, line: &str) -> (f64, f64) {
    let line = if line.is_empty() { "\u{200b}" } else { line };
    let h = svg_text_height(line, size, SvgFont::Arial);
    // The baseline sits at 1em.
    let ascent = (1854.0 * size / 2048.0).round();
    (size - ascent, h)
}

/// Centred text (edge labels) measures a hair lower in Chromium.
const CENTERED_TEXT_SHIFT: f64 = 1.0 / 1_048_576.0;

struct Ctx<'a> {
    theme: &'a Theme,
    /// Font size of the diagram's text, from the theme.
    size: f64,
    /// `config.fontSize`, which `calculateTextWidth` measures with.
    measure_size: f64,
    html: bool,
    edge_html: bool,
    elk: bool,
    look: &'a str,
    /// `handDrawnSeed`, the seed of rough.js.
    seed: i32,
}

/// Mermaid's `calculateTextWidth` with the configuration's font. The default
/// `fontFamily` ends with a semicolon, which makes the inline style invalid:
/// the text falls back to the page's serif font.
fn calculate_text_width(text: &str, size: f64) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let lines = crate::text::split_breaks(text);
    let measure = |font: SvgFont| {
        let (mut w, mut h, mut lh) = (0.0_f64, 0.0, 0.0_f64);
        for line in &lines {
            let line = if line.is_empty() { "\u{200b}" } else { line };
            let lw = match font {
                SvgFont::Arial => crate::text::arial_bbox_width(line, size),
                SvgFont::Times => svg_text_width(line, size, font),
            };
            w = w.max(lw).round();
            let ch = svg_text_height(line, size, font).round();
            h += ch;
            lh = lh.max(ch).round();
        }
        (w, h, lh)
    };
    let sans = measure(SvgFont::Arial);
    let own = measure(SvgFont::Times);
    if sans.1 > own.1 && sans.0 > own.0 && sans.2 > own.2 {
        sans.0
    } else {
        own.0
    }
}

/// A node label from `addText`.
struct NodeLabel {
    input: String,
    content: Content,
    style: String,
    center: bool,
    width: f64,
    height: f64,
    y_offset: f64,
    /// What `getBBox` sees of the label, from its top: offset and height.
    ink: (f64, f64),
}

fn label_font(style: &str, base: f64) -> (f64, bool) {
    let decls = cssom_declarations(style);
    let mut size = base;
    let mut bold = false;
    for (k, v, _) in &decls {
        match k.as_str() {
            "font-size" => {
                if let Ok(n) = v.trim_end_matches("px").trim().parse::<f64>() {
                    if n > 0.0 {
                        size = n;
                    }
                }
            }
            "font-weight" => {
                bold = v == "bold" || v == "bolder" || v.parse::<f64>().is_ok_and(|w| w >= 600.0)
            }
            _ => {}
        }
    }
    (size, bold)
}

impl NodeLabel {
    fn new(ctx: &Ctx, input: &str, y_offset: f64, style: &str, center: bool) -> Self {
        let content = Content::new(input);
        let (size, bold) = label_font(style, ctx.size);
        let (width, height, ink) = if ctx.html {
            let h = size * 1.5 * content.line_count() as f64;
            (layout_units(content.width(size, bold)), h, (0.0, h))
        } else {
            let (top, h) = content_text_box(&content, size);
            (content.svg_width(size, bold), h + 6.0, (top, h))
        };
        Self {
            input: input.to_string(),
            content,
            style: style.to_string(),
            center,
            width,
            height,
            y_offset,
            ink,
        }
    }
}

/// Appends `<g class="label">` with a node label, at `transform`.
fn draw_node_label(dom: &mut Dom, parent: NodeId, ctx: &Ctx, l: &NodeLabel, transform: String) {
    let g = dom.append(parent, "g");
    dom.attr(g, "class", "label")
        .attr(g, "style", l.style.clone())
        .attr(g, "transform", transform);
    if ctx.html {
        let fo = dom.append(g, "foreignObject");
        dom.num(fo, "width", l.width).num(fo, "height", l.height);
        let mut decls = cssom_declarations(&l.style);
        let max = calculate_text_width(&l.input, ctx.measure_size) + 50.0;
        for (k, v) in [
            ("display", "table-cell".to_string()),
            ("white-space", "nowrap".into()),
            ("line-height", "1.5".into()),
            ("max-width", format!("{}px", js_num(max))),
            (
                "text-align",
                if l.center { "center" } else { "left" }.to_string(),
            ),
        ] {
            match decls.iter_mut().find(|d| d.0 == k) {
                Some(slot) if slot.2 => {}
                Some(slot) => slot.1 = v,
                None => decls.push((k.to_string(), v, false)),
            }
        }
        let div = dom.append(fo, "div");
        let css = css_text(&decls);
        if l.style.is_empty() {
            dom.attr(div, "xmlns", "http://www.w3.org/1999/xhtml")
                .attr(div, "style", css);
        } else {
            dom.attr(div, "style", css)
                .attr(div, "xmlns", "http://www.w3.org/1999/xhtml");
        }
        let span = dom.append(div, "span");
        if !l.style.is_empty() {
            dom.attr(span, "style", l.style.clone());
        }
        dom.attr(span, "class", "nodeLabel markdown-node-label");
        dom.append_raw(span, l.content.html());
    } else {
        let lg = dom.append(g, "g");
        let rect = dom.append(lg, "rect");
        dom.attr(rect, "class", "background")
            .attr(rect, "style", "stroke: none");
        let text = dom.append(lg, "text");
        let text_style = node_text_style(&l.style);
        dom.attr(text, "y", "-10.1").attr(text, "style", text_style);
        svg_tspans(dom, text, &l.content, false, !l.center, &l.style);
    }
}

/// `createFormattedText`'s lines, then `requirementBox`'s restyling of the
/// first one.
fn svg_tspans(
    dom: &mut Dom,
    text: NodeId,
    content: &Content,
    middle: bool,
    start: bool,
    style: &str,
) {
    for (n, words) in content.words().iter().enumerate() {
        let outer = dom.append(text, "tspan");
        dom.attr(outer, "class", "text-outer-tspan row")
            .attr(outer, "x", "0")
            .attr(outer, "y", format!("{}em", js_num(n as f64 * 1.1 - 0.1)))
            .attr(outer, "dy", "1.1em");
        if middle {
            dom.attr(outer, "text-anchor", "middle");
        }
        if start && n == 0 {
            dom.attr(outer, "text-anchor", "start");
        }
        for (i, (w, kind)) in words.iter().enumerate() {
            let t = dom.append(outer, "tspan");
            dom.attr(
                t,
                "font-style",
                if *kind == Kind::Em {
                    "italic"
                } else {
                    "normal"
                },
            )
            .attr(t, "class", "text-inner-tspan")
            .attr(
                t,
                "font-weight",
                if *kind == Kind::Strong {
                    "bold"
                } else {
                    "normal"
                },
            );
            if n == 0 && !style.is_empty() {
                dom.attr(t, "style", style.to_string());
            }
            if n == 0 && start {
                dom.attr(t, "text-anchor", "start");
            }
            dom.text(t, if i == 0 { w.clone() } else { format!(" {w}") });
        }
    }
}

/// The box `getBBox` gives a label's SVG text: top and height.
fn content_text_box(content: &Content, size: f64) -> (f64, f64) {
    let first: Vec<String> = content
        .words()
        .first()
        .map(|w| w.iter().map(|w| w.0.clone()).collect())
        .unwrap_or_default();
    let (top, h) = svg_text_box(size, &first.join(" "));
    (top, h + (content.line_count() - 1) as f64 * 1.1 * size)
}

/// `createText`'s style for an SVG node label's `<text>`.
fn node_text_style(style: &str) -> String {
    let mut s = style.to_string();
    if s.contains("stroke:") {
        s = s.replacen("stroke:", "lineColor:", 1);
    }
    let s = remove_decls(&s, "stroke:");
    let s = remove_decls(&s, "stroke-width:");
    let s = remove_decls(&s, "fill:");
    s.replace("color:", "fill:")
}

/// `s.replace(/<prefix>[^;]+;?/g, '')`.
fn remove_decls(s: &str, prefix: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(prefix) {
        let after = &rest[i + prefix.len()..];
        let len = after.find(';').unwrap_or(after.len());
        if len == 0 {
            out.push_str(&rest[..i + prefix.len()]);
            rest = after;
            continue;
        }
        out.push_str(&rest[..i]);
        let skip = len + usize::from(after[len..].starts_with(';'));
        rest = &after[skip..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// Nodes

struct Node<'a> {
    name: &'a str,
    style: &'a NodeStyle,
    labels: Vec<NodeLabel>,
    type_height: f64,
    name_height: f64,
    accumulated: f64,
    width: f64,
    height: f64,
    styles: Vec<(String, String)>,
    node_styles: String,
    /// [`Node::hand_drawn_bbox`], once measured.
    hd_bbox: Option<(f64, f64, f64, f64)>,
}

impl<'a> Node<'a> {
    fn new(ctx: &Ctx, name: &'a str, kind: &str, body: Vec<String>, style: &'a NodeStyle) -> Self {
        let styles = styles_map(&style.declarations);
        let (label_styles, node_styles) = styles_to_string(&styles);
        let mut labels = Vec::new();
        let add = |labels: &mut Vec<NodeLabel>, text: &str, y: f64, st: &str, center: bool| {
            if text.is_empty() {
                return 0.0;
            }
            let l = NodeLabel::new(ctx, text, y, st, center);
            let h = l.height;
            labels.push(l);
            h
        };
        let type_height = add(
            &mut labels,
            &format!("&lt;&lt;{kind}&gt;&gt;"),
            0.0,
            &label_styles,
            true,
        );
        let mut acc = type_height;
        let bold = format!("{label_styles}; font-weight: bold;");
        let name_height = add(&mut labels, name, acc, &bold, true);
        acc += name_height + GAP;
        let center = !ctx.elk;
        let n = body.len();
        for (i, text) in body.iter().enumerate() {
            let h = add(&mut labels, text, acc, &label_styles, center);
            if i + 1 < n {
                acc += h;
            }
        }
        // `getBBox` of the labels: centred on x = 0, stacked from the first.
        let width = labels.iter().map(|l| l.width).fold(0.0, f64::max);
        let top = labels
            .iter()
            .map(|l| -l.height / 2.0 + l.y_offset + l.ink.0)
            .fold(f64::INFINITY, f64::min);
        let bottom = labels
            .iter()
            .map(|l| -l.height / 2.0 + l.y_offset + l.ink.0 + l.ink.1)
            .fold(f64::NEG_INFINITY, f64::max);
        let height = if labels.is_empty() { 0.0 } else { bottom - top };
        Self {
            name,
            style,
            labels,
            type_height,
            name_height,
            accumulated: acc,
            width: width + PADDING,
            height: height + PADDING,
            styles,
            node_styles,
            hd_bbox: None,
        }
    }

    /// The size Mermaid lays the node out with.
    fn layout_size(&self) -> (f64, f64) {
        self.hd_bbox
            .map_or((self.width, self.height), |b| (b.2, b.3))
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.styles
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// The rough.js options of the outline: `userNodeOverrides(node, {})`,
    /// with no roughness and a solid fill outside the hand-drawn look.
    fn rough_options(&self, ctx: &Ctx) -> rough::Options {
        let stroke_color = self
            .get("stroke")
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| ctx.theme.s("nodeBorder"));
        let rough_width = self
            .get("stroke-width")
            .filter(|v| !v.is_empty())
            .map(|v| v.replacen("px", "", 1))
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(1.3);
        let mut options = if ctx.look == "handDrawn" {
            rough::Options::mermaid_node(rough_width, ctx.seed)
        } else {
            rough::Options::mermaid_classic(rough_width, ctx.seed)
        };
        options.stroke = stroke_color != "none";
        options
    }

    /// `getBBox` of the outline (`updateNodeBounds(node, rect)`), relative
    /// to the node's center, in the hand-drawn look, where rough.js strokes
    /// overflow the nominal box.
    fn hand_drawn_bbox(&self, ctx: &Ctx) -> Option<(f64, f64, f64, f64)> {
        if ctx.look != "handDrawn" {
            return None;
        }
        let (w, h) = (self.width, self.height);
        rough::rectangle(-w / 2.0, -h / 2.0, w, h, &self.rough_options(ctx)).bbox()
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_node(
    dom: &mut Dom,
    parent: NodeId,
    ctx: &Ctx,
    id: &str,
    node: &Node,
    index: usize,
    center: Point,
) {
    let theme = ctx.theme;
    let g = dom.append(parent, "g");
    let hand = ctx.look == "handDrawn";
    let classes = format!(
        "{} {} ",
        if hand { "rough-node" } else { "node" },
        node.style.classes.join(" ")
    );
    dom.attr(g, "class", classes.trim_end().to_string()).attr(
        g,
        "id",
        format!("{id}-{}", node.name),
    );
    let (w, h) = (node.width, node.height);
    let (x, y) = (-w / 2.0, -h / 2.0);

    // Outline.
    let fill_color = node
        .get("fill")
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| theme.s("mainBkg"));
    let stroke_color = node
        .get("stroke")
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| theme.s("nodeBorder"));
    let stroke_width = node
        .get("stroke-width")
        .filter(|v| !v.is_empty())
        .map(|v| v.replacen("px", "", 1))
        .unwrap_or_else(|| "1.3".into());
    let dash = match node.get("stroke-dasharray") {
        None | Some("") => "0 0".to_string(),
        Some(v) => {
            let parts: Vec<f64> = v
                .split_whitespace()
                .map(|p| p.parse::<f64>().unwrap_or(0.0))
                .collect();
            match parts.len() {
                1 => format!("{} {}", js_num(parts[0]), js_num(parts[0])),
                _ => format!("{} {}", js_num(parts[0]), js_num(parts[1])),
            }
        }
    };
    let border = palette(theme, "borderColorArray");
    let paint_styles = !node.node_styles.is_empty()
        && !hand
        && (!theme.get("requirementEdgeLabelBackground").is_nullish() || !border.is_empty());
    let outline = dom.append(g, "g");
    // `rc.rectangle(x, y, w, h, userNodeOverrides(node, {}))`, with no
    // roughness and a solid fill outside the hand-drawn look.
    let options = node.rough_options(ctx);
    let shape = rough::rectangle(x, y, w, h, &options);
    let mut painted = Vec::new();
    for set in &shape.sets {
        let path = dom.append(outline, "path");
        painted.push(path);
        dom.attr(path, "d", set.to_path());
        match set.kind {
            rough::SetKind::FillSketch => {
                dom.attr(path, "stroke", fill_color.clone())
                    .attr(path, "stroke-width", "1.5")
                    .attr(path, "fill", "none")
                    .attr(path, "stroke-dasharray", "0 0");
            }
            rough::SetKind::FillPath => {
                dom.attr(path, "stroke", "none")
                    .attr(path, "stroke-width", "0")
                    .attr(path, "fill", fill_color.clone());
            }
            rough::SetKind::Path => {
                dom.attr(path, "stroke", stroke_color.clone())
                    .attr(path, "stroke-width", stroke_width.clone())
                    .attr(path, "fill", "none")
                    .attr(path, "stroke-dasharray", dash.clone());
            }
        }
    }
    dom.attr(outline, "class", "basic label-container outer-path")
        .attr(outline, "style", node.node_styles.clone());
    if !border.is_empty() {
        dom.attr(
            g,
            "data-color-id",
            format!("color-{}", index % border.len()),
        );
    }

    // Labels, moved now that the outline is centred.
    for (i, l) in node.labels.iter().enumerate() {
        let (tx, ty) = (-l.width / 2.0, -l.height / 2.0 + l.y_offset);
        let new_y = ty - h / 2.0;
        let new_x = if i < 2 { tx } else { x + PADDING / 2.0 };
        draw_node_label(
            dom,
            g,
            ctx,
            l,
            format!("translate({}, {})", js_num(new_x), js_num(new_y + PADDING)),
        );
    }

    // Divider below the name.
    if node.accumulated > node.type_height + node.name_height + GAP {
        let line_y = y + node.type_height + node.name_height + GAP;
        let divider = dom.append(g, "g");
        let shape = if ctx.look == "neo" {
            let points = [
                [x, line_y],
                [x + w, line_y],
                [x + w, line_y + 0.001],
                [x, line_y + 0.001],
            ];
            rough::polygon(&points, &options)
        } else {
            rough::line(x, line_y, x + w, line_y, &options)
        };
        for set in &shape.sets {
            let path = dom.append(divider, "path");
            painted.push(path);
            dom.attr(path, "d", set.to_path());
            match set.kind {
                rough::SetKind::FillSketch => {
                    dom.attr(path, "stroke", fill_color.clone())
                        .attr(path, "stroke-width", "1.5")
                        .attr(path, "fill", "none")
                        .attr(path, "stroke-dasharray", "0 0");
                }
                rough::SetKind::FillPath => {
                    dom.attr(path, "stroke", "none")
                        .attr(path, "stroke-width", "0")
                        .attr(path, "fill", fill_color.clone())
                        .attr(path, "fill-rule", "evenodd");
                }
                rough::SetKind::Path => {
                    dom.attr(path, "stroke", stroke_color.clone())
                        .attr(path, "stroke-width", stroke_width.clone())
                        .attr(path, "fill", "none")
                        .attr(path, "stroke-dasharray", dash.clone());
                }
            }
        }
        dom.attr(divider, "class", "divider");
    }
    if paint_styles {
        for path in painted {
            dom.attr(path, "style", node.node_styles.clone());
        }
    }
    dom.attr(g, "data-look", ctx.look.to_string());
    dom.attr(
        g,
        "transform",
        format!("translate({}, {})", js_num(center.x), js_num(center.y)),
    );
}

// ---------------------------------------------------------------------------
// Edge labels

struct EdgeLabel {
    content: Content,
    width: f64,
    height: f64,
    /// SVG labels: the text's bounding box.
    text_box: (f64, f64, f64, f64),
}

impl EdgeLabel {
    fn new(ctx: &Ctx, input: &str) -> Self {
        let content = Content::new(input);
        let w = if ctx.edge_html {
            layout_units(content.width(ctx.size, false))
        } else {
            content.svg_width(ctx.size, false)
        };
        if ctx.edge_html {
            let height = ctx.size * 1.5 * content.line_count() as f64;
            Self {
                content,
                width: w,
                height,
                text_box: (0.0, 0.0, w, 0.0),
            }
        } else {
            let (top, h) = content_text_box(&content, ctx.size);
            let (top, h) = (top + CENTERED_TEXT_SHIFT, h - CENTERED_TEXT_SHIFT);
            Self {
                content,
                width: w + 4.0,
                // The group's box, in single precision, loses one more step.
                height: h + 4.0 - CENTERED_TEXT_SHIFT,
                text_box: (-w / 2.0, top, w, h),
            }
        }
    }
}

fn draw_edge_label(dom: &mut Dom, parent: NodeId, ctx: &Ctx, l: &EdgeLabel, id: &str) -> NodeId {
    let g = dom.append(parent, "g");
    dom.attr(g, "class", "edgeLabel");
    let label = dom.append(g, "g");
    dom.attr(label, "class", "label")
        .attr(label, "data-id", id.to_string());
    if ctx.edge_html {
        dom.attr(
            label,
            "transform",
            format!(
                "translate({}, {})",
                js_num(-l.width / 2.0),
                js_num(-l.height / 2.0)
            ),
        );
        let fo = dom.append(label, "foreignObject");
        dom.num(fo, "width", l.width).num(fo, "height", l.height);
        let div = dom.append(fo, "div");
        dom.attr(div, "xmlns", "http://www.w3.org/1999/xhtml")
            .attr(div, "class", "labelBkg")
            .attr(
                div,
                "style",
                "display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 200px; text-align: center;",
            );
        let span = dom.append(div, "span");
        dom.attr(span, "class", "edgeLabel");
        dom.append_raw(span, l.content.html());
    } else {
        let (bx, by, bw, bh) = l.text_box;
        dom.attr(
            label,
            "transform",
            format!(
                "translate({}, {})",
                js_num(-(bx + bw / 2.0)),
                js_num(-(by + bh / 2.0))
            ),
        );
        let lg = dom.append(label, "g");
        let rect = dom.append(lg, "rect");
        dom.attr(rect, "class", "background")
            .attr(rect, "style", "")
            .num(rect, "x", bx - 2.0)
            .num(rect, "y", by - 2.0)
            .num(rect, "width", bw + 4.0)
            .num(rect, "height", bh + 4.0);
        let text = dom.append(lg, "text");
        dom.attr(text, "y", "-10.1")
            .attr(text, "text-anchor", "middle")
            .attr(text, "style", "");
        svg_tspans(dom, text, &l.content, true, false, "");
    }
    g
}

// ---------------------------------------------------------------------------
// Edges

/// `generateRoundedPath(points, 5)`.
fn rounded_path(pts: &[Point]) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            d.push_str(&format!("M{},{}", js_num(p.x), js_num(p.y)));
            continue;
        }
        if i + 1 < pts.len() {
            let (a, b) = (pts[i - 1], pts[i + 1]);
            let (l1, l2) = (elk::dist(a, *p), elk::dist(*p, b));
            if l1 >= 1e-5 && l2 >= 1e-5 {
                let (nx1, ny1) = ((p.x - a.x) / l1, (p.y - a.y) / l1);
                let (nx2, ny2) = ((b.x - p.x) / l2, (b.y - p.y) / l2);
                let angle = (nx1 * nx2 + ny1 * ny2).clamp(-1.0, 1.0).browser_acos();
                if angle >= 1e-5 && (std::f64::consts::PI - angle).abs() >= 1e-5 {
                    let cut = (5.0 / (angle / 2.0).browser_sin())
                        .min(l1 / 2.0)
                        .min(l2 / 2.0);
                    d.push_str(&format!(
                        "L{},{}Q{},{} {},{}",
                        js_num(p.x - nx1 * cut),
                        js_num(p.y - ny1 * cut),
                        js_num(p.x),
                        js_num(p.y),
                        js_num(p.x + nx2 * cut),
                        js_num(p.y + ny2 * cut)
                    ));
                    continue;
                }
            }
        }
        d.push_str(&format!("L{},{}", js_num(p.x), js_num(p.y)));
    }
    d
}

// ---------------------------------------------------------------------------

/// A relationship between two drawn nodes.
struct EdgeData {
    counter: usize,
    from: usize,
    to: usize,
    kind: RelationshipType,
    label: EdgeLabel,
}

/// Where the layout put the nodes, edges and edge labels.
struct Placement {
    /// Node centers.
    centers: Vec<Point>,
    /// Edge routes.
    polylines: Vec<Option<Vec<Point>>>,
    /// Edge label centers.
    label_centers: Vec<Option<Point>>,
    /// The laid out `LayoutData` (ELK only), for the line hops.
    data: Option<LayoutData>,
    /// grid: each edge as `insertEdge` draws it, and its label helper node
    /// (id and center).
    grid: Option<Vec<GridEdge>>,
    /// `layered`: the routed edges.
    routed: Option<Vec<Option<RoutedEdge>>>,
}

/// A grid edge as `insertEdge` draws it, and its label helper node (id and
/// center).
type GridEdge = (Option<crate::grid::GridEdgePaint>, Option<(String, Point)>);

/// The `LayoutData` Mermaid's ELK layout of a requirement diagram receives:
/// `requirementDb.getData()` (requirements, then elements, all
/// `requirementBox`; one edge per relationship) with the sizes
/// `render.ts` measures and the edge fields `prepareLayoutForElk` fills in.
fn layout_data(diagram: &Requirement, nodes: &[Node], edges: &[EdgeData]) -> LayoutData {
    let raw = diagram.config.raw.as_ref();
    let grid = diagram.config.layout.as_deref() == Some("grid");
    let elk = |key: &str| raw.and_then(|r| r.path(&format!("elk.{key}")));
    let elk_bool = |key: &str, default: bool| elk(key).and_then(Value::as_bool).unwrap_or(default);
    let elk_str = |key: &str| elk(key).and_then(Value::as_str).map(str::to_string);
    let line_hops = match elk("lineHops") {
        Some(Value::Bool(b)) => OptValue::Bool(*b),
        Some(Value::Str(s)) => OptValue::Str(s.clone()),
        _ => OptValue::Bool(true),
    };
    let direction = match diagram.direction {
        Direction::TopBottom => "TB",
        Direction::BottomTop => "BT",
        Direction::LeftRight => "LR",
        Direction::RightLeft => "RL",
    };
    let mut data = LayoutData {
        nodes: nodes
            .iter()
            .map(|n| ElkNode {
                id: n.name.to_string(),
                shape: Some("requirementBox".into()),
                outline: Outline::Rect,
                width: Some(n.layout_size().0),
                height: Some(n.layout_size().1),
                ..ElkNode::default()
            })
            .collect(),
        edges: edges
            .iter()
            .map(|e| {
                let contains = e.kind == RelationshipType::Contains;
                let label = format!("&lt;&lt;{}&gt;&gt;", e.kind.label());
                ElkEdge {
                    id: format!("{}-{}-{}", nodes[e.from].name, nodes[e.to].name, e.counter),
                    start: Some(nodes[e.from].name.to_string()),
                    end: Some(nodes[e.to].name.to_string()),
                    label: Some(label.clone()),
                    width: Some(e.label.width),
                    height: Some(e.label.height),
                    arrow_type_start: Some(
                        if contains { "requirement_contains" } else { "" }.into(),
                    ),
                    arrow_type_end: Some(if contains { "" } else { "requirement_arrow" }.into()),
                    render: EdgeRender {
                        type_: Some("normal".into()),
                        thickness: Some("normal".into()),
                        pattern: Some(if contains { "normal" } else { "dashed" }.into()),
                        style: Some(vec![
                            "fill:none".into(),
                            if contains {
                                ""
                            } else {
                                "stroke-dasharray: 10,7"
                            }
                            .into(),
                        ]),
                        classes: Some("relationshipLine".into()),
                        labelpos: Some("c".into()),
                        label_type: Some("markdown".into()),
                        text: Some(label),
                        ..EdgeRender::default()
                    },
                    ..ElkEdge::default()
                }
            })
            .collect(),
        direction: Some(direction.into()),
        elk: Some(ElkConfig {
            merge_edges: Some(elk_bool("mergeEdges", false)),
            straighten_edges: Some(elk_bool("straightenEdges", true)),
            line_hops: Some(line_hops),
            preset: Some(elk_str("preset").unwrap_or_else(|| "default".into())),
            node_placement_strategy: elk_str("nodePlacementStrategy"),
            node_placement_alignment: elk_str("nodePlacementAlignment"),
            cycle_breaking_strategy: elk_str("cycleBreakingStrategy"),
            layering_strategy: elk_str("layeringStrategy"),
            layering_layer_bound: Some(
                elk("layeringLayerBound")
                    .and_then(Value::as_f64)
                    .unwrap_or(4.0),
            ),
            force_node_model_order: Some(elk_bool("forceNodeModelOrder", false)),
            consider_model_order: Some(
                elk_str("considerModelOrder").unwrap_or_else(|| "NODES_AND_EDGES".into()),
            ),
            keep_entry_node_on_top: Some(elk_bool("keepEntryNodeOnTop", false)),
            orient_feedback_edges: Some(elk_bool("orientFeedbackEdges", true)),
        }),
        algorithm: Some(if grid { "grid" } else { "elk.layered" }.into()),
        grid: grid
            .then(|| raw.and_then(|r| r.get("grid")).cloned())
            .flatten(),
        ..LayoutData::default()
    };
    if !grid {
        prepare_layout(&mut data);
    }
    data
}

#[cfg(test)]
thread_local! {
    /// The last ELK `LayoutData`, before and after the layout (tests).
    pub(super) static LAST_LAYOUT: std::cell::RefCell<Option<(LayoutData, LayoutData)>> =
        const { std::cell::RefCell::new(None) };
}

/// Lays the diagram out with Mermaid's ELK glue, or `None` when ELK fails.
fn elk_placement(diagram: &Requirement, nodes: &[Node], edges: &[EdgeData]) -> Option<Placement> {
    let mut data = layout_data(diagram, nodes, edges);
    #[cfg(test)]
    let before = data.clone();
    let routed = if diagram.config.layout.as_deref() == Some("layered") {
        let raw = diagram.config.raw.as_ref();
        // `requirementRenderer.ts`: `state.nodeSpacing ?? 50`.
        let spacing = |key: &str| match raw.and_then(|r| r.path(key)) {
            Some(Value::Num(n)) => Some(*n),
            Some(_) => None,
            None => Some(50.0),
        };
        let settings = crate::layered::mermaid::Settings::from_config(
            raw,
            spacing("state.nodeSpacing"),
            spacing("state.rankSpacing"),
        );
        data.elk = Some(crate::layered::mermaid::line_hops_config(raw));
        let routes = crate::layered::mermaid::run(&mut data, &settings).ok()?;
        Some(
            routes
                .into_iter()
                .zip(&data.edges)
                .map(|(route, e)| {
                    route.map(|route| {
                        RoutedEdge::new(
                            route,
                            e.curve.as_deref(),
                            e.arrow_type_start.as_deref(),
                            e.arrow_type_end.as_deref(),
                        )
                    })
                })
                .collect(),
        )
    } else {
        None
    };
    let grid = if diagram.config.layout.as_deref() == Some("grid") {
        // The labels are helper nodes, measured as node labels.
        let painted = crate::grid::lay_out(&mut data, |k| {
            edges.get(k).map(|e| (e.label.width, e.label.height))
        })
        .ok()?;
        let helpers = data.edges.iter().map(|e| {
            let id = e.label_node_id.as_deref()?;
            let n = data.nodes.iter().find(|n| n.id == id)?;
            Some((id.to_string(), Point { x: n.x?, y: n.y? }))
        });
        Some(
            painted
                .into_iter()
                .zip(helpers.collect::<Vec<_>>())
                .collect::<Vec<_>>(),
        )
    } else {
        if routed.is_none() {
            mermaid::layout(&mut data).ok()?;
        }
        None
    };
    #[cfg(test)]
    LAST_LAYOUT.with(|l| *l.borrow_mut() = Some((before, data.clone())));
    // Without groups the nodes keep their order.
    let point = |p: &P| Point { x: p.x, y: p.y };
    if let Some(grid) = grid {
        return Some(Placement {
            centers: data
                .nodes
                .iter()
                .take(nodes.len())
                .map(|n| Point {
                    x: n.x.unwrap_or(0.0),
                    y: n.y.unwrap_or(0.0),
                })
                .collect(),
            polylines: grid
                .iter()
                .map(|(p, _)| p.as_ref().map(|p| p.points.iter().map(point).collect()))
                .collect(),
            label_centers: vec![None; edges.len()],
            data: Some(data),
            grid: Some(grid),
            routed: None,
        });
    }
    Some(Placement {
        centers: data
            .nodes
            .iter()
            .map(|n| Point {
                x: n.x.unwrap_or(0.0),
                y: n.y.unwrap_or(0.0),
            })
            .collect(),
        polylines: data
            .edges
            .iter()
            .map(|e| e.points.as_ref().map(|ps| ps.iter().map(point).collect()))
            .collect(),
        label_centers: data
            .edges
            .iter()
            .map(|e| Some(Point { x: e.x?, y: e.y? }))
            .collect(),
        data: Some(data),
        grid: None,
        routed,
    })
}

/// `getTotalLength()` of an edge path rewritten with line hops: Blink
/// turns each semicircle hop (`A r,r 0 0 sweep x,y`) into two cubic curves
/// before measuring the path.
fn hop_path_length(d: &str) -> f64 {
    let mut cur = (0.0, 0.0);
    let mut normalized = String::new();
    let mut cmds: Vec<(char, Vec<f64>)> = Vec::new();
    for (k, c) in d.char_indices() {
        if c.is_ascii_alphabetic() {
            let end = d[k + 1..]
                .find(|ch: char| ch.is_ascii_alphabetic())
                .map_or(d.len(), |e| k + 1 + e);
            let nums = d[k + 1..end]
                .split(|ch: char| ch == ',' || ch.is_whitespace())
                .filter(|v| !v.is_empty())
                .filter_map(|v| v.parse().ok())
                .collect();
            cmds.push((c, nums));
        }
    }
    for (c, nums) in cmds {
        let num = |k: usize| nums.get(k).copied().unwrap_or(0.0);
        match c {
            'A' => {
                for (p1, p2, p3) in
                    arc_to_cubics(cur, (num(0), num(1)), num(4) != 0.0, (num(5), num(6)))
                {
                    normalized.push_str(&format!(
                        "C{},{} {},{} {},{}",
                        p1.0, p1.1, p2.0, p2.1, p3.0, p3.1
                    ));
                }
                cur = (num(5), num(6));
            }
            _ => {
                normalized.push(c);
                let parts: Vec<String> = nums.iter().map(|v| v.to_string()).collect();
                normalized.push_str(&parts.join(","));
                if nums.len() >= 2 {
                    cur = (nums[nums.len() - 2], nums[nums.len() - 1]);
                }
            }
        }
    }
    f64::from(crate::flowchart::path_length::total_length(&normalized))
}

/// Blink's `DecomposeArcToCubic` for an arc without rotation whose large
/// arc flag is clear, in single precision: the cubic curves it measures.
#[allow(clippy::type_complexity)]
fn arc_to_cubics(
    from: (f64, f64),
    radii: (f64, f64),
    sweep: bool,
    to: (f64, f64),
) -> Vec<((f32, f32), (f32, f32), (f32, f32))> {
    let (p1, p2) = ((from.0 as f32, from.1 as f32), (to.0 as f32, to.1 as f32));
    let (mut rx, mut ry) = ((radii.0 as f32).abs(), (radii.1 as f32).abs());
    if rx == 0.0 || ry == 0.0 || p1 == p2 {
        return Vec::new();
    }
    let mid = ((p1.0 - p2.0) * 0.5, (p1.1 - p2.1) * 0.5);
    let radii_scale = mid.0 * mid.0 / (rx * rx) + mid.1 * mid.1 / (ry * ry);
    if radii_scale > 1.0 {
        rx *= radii_scale.sqrt();
        ry *= radii_scale.sqrt();
    }
    // `AffineTransform` maps in double precision.
    let unit = |p: (f32, f32)| {
        (
            (f64::from(p.0) * (1.0 / f64::from(rx))) as f32,
            (f64::from(p.1) * (1.0 / f64::from(ry))) as f32,
        )
    };
    let back = |p: (f32, f32)| {
        (
            (f64::from(p.0) * f64::from(rx)) as f32,
            (f64::from(p.1) * f64::from(ry)) as f32,
        )
    };
    let (q1, q2) = (unit(p1), unit(p2));
    let mut delta = (q2.0 - q1.0, q2.1 - q1.1);
    let d = delta.0 * delta.0 + delta.1 * delta.1;
    let mut scale = (1.0 / d - 0.25f32).max(0.0).sqrt();
    if !sweep {
        // `arc_sweep == arc_large` (the large arc flag is clear).
        scale = -scale;
    }
    delta = (delta.0 * scale, delta.1 * scale);
    let center = ((q1.0 + q2.0) * 0.5 - delta.1, (q1.1 + q2.1) * 0.5 + delta.0);
    let theta1 = (q1.1 - center.1).browser_atan2(q1.0 - center.0);
    let theta2 = (q2.1 - center.1).browser_atan2(q2.0 - center.0);
    let mut theta_arc = theta2 - theta1;
    let two_pi = std::f32::consts::PI * 2.0;
    if theta_arc < 0.0 && sweep {
        theta_arc += two_pi;
    } else if theta_arc > 0.0 && !sweep {
        theta_arc -= two_pi;
    }
    let segments = (theta_arc / (std::f32::consts::FRAC_PI_2 + 0.001))
        .abs()
        .ceil() as i32;
    let mut out = Vec::new();
    for i in 0..segments {
        let start = theta1 + i as f32 * theta_arc / segments as f32;
        let end = theta1 + (i + 1) as f32 * theta_arc / segments as f32;
        let t = (8.0 / 6.0f32) * (0.25 * (end - start)).browser_tan();
        let (ss, cs, se, ce) = (
            start.browser_sin(),
            start.browser_cos(),
            end.browser_sin(),
            end.browser_cos(),
        );
        let c1 = (cs - t * ss + center.0, ss + t * cs + center.1);
        let target = (ce + center.0, se + center.1);
        let c2 = (target.0 + t * se, target.1 - t * ce);
        out.push((back(c1), back(c2), back(target)));
    }
    out
}

/// Renders the requirement diagram to SVG, as Mermaid 12.3 does.
pub fn render(diagram: &Requirement, options: &RenderOptions) -> String {
    let config = &diagram.config;
    let raw = config.raw.as_ref();
    let theme = Theme::resolve(config, "requirement");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let look = config.look.clone().unwrap_or_else(|| "neo".into());
    let look = look.as_str();
    let style_options = StyleOptions {
        theme: &theme,
        look,
        svg_id: &svg_id,
    };
    let css = stylesheet(
        &style_options,
        &diagram_css(&theme, &style_options, look),
        &user_styles(config),
    );
    let global = |key: &str| raw.and_then(|r| r.get(key));
    let html = global("htmlLabels")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let edge_html = global("htmlLabels")
        .and_then(Value::as_bool)
        .or_else(|| {
            raw.and_then(|r| r.path("flowchart.htmlLabels"))
                .and_then(Value::as_bool)
        })
        .unwrap_or(true);
    let elk_layout = !matches!(
        config.layout.as_deref(),
        Some("dagre" | "dagre-wrapper" | "dagre-d3")
    );
    let size = font_size(&theme.get("fontSize")).unwrap_or(16.0);
    let measure_size = global("fontSize")
        .and_then(|v| match v {
            Value::Num(n) => Some(*n),
            Value::Str(s) => s.trim_end_matches("px").trim().parse().ok(),
            _ => None,
        })
        .unwrap_or(16.0);
    let ctx = Ctx {
        theme: &theme,
        size,
        measure_size,
        html,
        edge_html,
        elk: config.layout.as_deref().unwrap_or("elk") == "elk",
        look,
        seed: config.hand_drawn_seed(),
    };

    // Nodes: requirements, then elements.
    let mut nodes = Vec::new();
    for node in &diagram.requirements {
        let mut body = Vec::with_capacity(4);
        body.push(match node.id.as_deref().filter(|v| !v.is_empty()) {
            Some(v) => format!("ID: {v}"),
            None => String::new(),
        });
        body.push(match node.text.as_deref().filter(|v| !v.is_empty()) {
            Some(v) => format!("Text: {v}"),
            None => String::new(),
        });
        body.push(match node.risk {
            Some(r) => format!("Risk: {}", r.label()),
            None => String::new(),
        });
        body.push(match node.verification {
            Some(m) => format!("Verification: {}", m.label()),
            None => String::new(),
        });
        nodes.push(Node::new(
            &ctx,
            &node.name,
            node.kind.label(),
            body,
            &node.style,
        ));
    }
    for node in &diagram.elements {
        let body = vec![
            match node.kind.as_deref().filter(|v| !v.is_empty()) {
                Some(v) => format!("Type: {v}"),
                None => String::new(),
            },
            match node.doc_ref.as_deref().filter(|v| !v.is_empty()) {
                Some(v) => format!("Doc Ref: {v}"),
                None => String::new(),
            },
        ];
        nodes.push(Node::new(&ctx, &node.name, "Element", body, &node.style));
    }
    for node in &mut nodes {
        node.hd_bbox = node.hand_drawn_bbox(&ctx);
    }
    let index_of = |name: &str| nodes.iter().position(|n| n.name == name);

    // Edges.
    let edges: Vec<EdgeData> = diagram
        .relationships
        .iter()
        .enumerate()
        .filter_map(|(counter, r)| {
            Some(EdgeData {
                counter,
                from: index_of(&r.source)?,
                to: index_of(&r.target)?,
                kind: r.kind,
                label: EdgeLabel::new(&ctx, &format!("&lt;&lt;{}&gt;&gt;", r.kind.label())),
            })
        })
        .collect();

    // Layout.
    let dims: Vec<GNode> = nodes
        .iter()
        .map(|n| GNode {
            w: n.width,
            h: n.height,
            cluster: None,
        })
        .collect();
    let gedges: Vec<GEdge> = edges
        .iter()
        .map(|e| GEdge {
            from: End::Node(e.from),
            to: End::Node(e.to),
            min_len: 1,
            label: Some((e.label.width, e.label.height)),
        })
        .collect();
    let state = |key: &str| config.lookup("state", key);
    let placed = if elk_layout {
        elk_placement(diagram, &nodes, &edges)
    } else {
        None
    }
    .unwrap_or_else(|| {
        let mut geometry = dagre_geometry(
            diagram.direction,
            &dims,
            &gedges,
            number(state("nodeSpacing"), 50.0, 0.0),
            number(state("rankSpacing"), 50.0, 0.0),
        );
        for (j, e) in edges.iter().enumerate() {
            if geometry.label_rects[j].is_none() {
                if let Some(points) = geometry.polylines[j].as_ref() {
                    if let Some(&c) = points.get(points.len() / 2) {
                        geometry.label_rects[j] =
                            Some(Rect::around(c, e.label.width, e.label.height));
                    }
                }
            }
        }
        Placement {
            centers: geometry.node_rects.iter().map(|r| r.center()).collect(),
            polylines: geometry.polylines.clone(),
            // The label box is the label rounded up; Mermaid centres the
            // label on the box's top left corner plus its own half size.
            label_centers: geometry
                .label_rects
                .iter()
                .zip(&edges)
                .map(|(r, e)| {
                    r.map(|rect| Point {
                        x: rect.x + e.label.width / 2.0,
                        y: rect.y + e.label.height / 2.0,
                    })
                })
                .collect(),
            data: None,
            grid: None,
            routed: None,
        }
    });

    // Paint.
    let mut dom = doc::root(id);
    // `doc::root` creates the placeholder `<g>` right after the root.
    let top: NodeId = 1;
    let neo = look == "neo";
    let stroke_width = theme.s("strokeWidth");
    // Markers: `requirement_contains`, then `requirement_arrow`.
    {
        let defs = dom.append(top, "defs");
        let m = dom.append(defs, "marker");
        dom.attr(
            m,
            "id",
            format!("{id}_requirement-requirement_containsStart"),
        )
        .attr(m, "refX", "0")
        .attr(m, "refY", "10")
        .attr(m, "markerWidth", "20")
        .attr(m, "markerHeight", "20")
        .attr(m, "orient", "auto");
        if neo {
            dom.attr(m, "markerUnits", "userSpaceOnUse");
        }
        let g = dom.append(m, "g");
        let c = dom.append(g, "circle");
        dom.attr(c, "cx", "10")
            .attr(c, "cy", "10")
            .attr(c, "r", "9")
            .attr(c, "fill", "none");
        let l1 = dom.append(g, "line");
        dom.attr(l1, "x1", "1")
            .attr(l1, "x2", "19")
            .attr(l1, "y1", "10")
            .attr(l1, "y2", "10");
        let l2 = dom.append(g, "line");
        dom.attr(l2, "y1", "1")
            .attr(l2, "y2", "19")
            .attr(l2, "x1", "10")
            .attr(l2, "x2", "10");
        if neo {
            for n in [c, l1, l2] {
                dom.attr(n, "stroke-width", stroke_width.clone());
            }
        }
        let defs = dom.append(top, "defs");
        let m = dom.append(defs, "marker");
        dom.attr(m, "id", format!("{id}_requirement-requirement_arrowEnd"))
            .attr(m, "refX", "20")
            .attr(m, "refY", "10")
            .attr(m, "markerWidth", "20")
            .attr(m, "markerHeight", "20")
            .attr(m, "orient", "auto");
        if neo {
            dom.attr(m, "markerUnits", "userSpaceOnUse")
                .attr(m, "stroke-width", stroke_width.clone())
                .attr(m, "viewBox", "0 0 25 20");
        }
        let p = dom.append(m, "path");
        dom.attr(p, "d", "M0,0\n      L20,10\n      M20,10\n      L0,20");
        if neo {
            dom.attr(p, "stroke-linejoin", "miter");
        }
    }
    let root = dom.append(top, "g");
    dom.attr(root, "class", "root");
    let clusters = dom.append(root, "g");
    dom.attr(clusters, "class", "clusters");
    let edge_paths = dom.append(root, "g");
    dom.attr(
        edge_paths,
        "class",
        if elk_layout {
            "edges edgePaths"
        } else {
            "edgePaths"
        },
    );
    let edge_labels = dom.append(root, "g");
    dom.attr(edge_labels, "class", "edgeLabels");
    let nodes_g = dom.append(root, "g");
    dom.attr(nodes_g, "class", "nodes");

    let mut bounds = Bounds::default();
    let mut label_groups = Vec::new();
    let grid = placed.grid.as_ref();
    for e in edges.iter().filter(|_| grid.is_none()) {
        let edge_id = format!("{}-{}-{}", nodes[e.from].name, nodes[e.to].name, e.counter);
        label_groups.push(draw_edge_label(
            &mut dom,
            edge_labels,
            &ctx,
            &e.label,
            &edge_id,
        ));
    }
    for (i, node) in nodes.iter().enumerate() {
        let c = placed.centers[i];
        match node.hd_bbox {
            // The outline's box mapped through the translation, read back
            // as Blink parses it: each edge offset in single precision.
            Some((bx, by, bw, bh)) => {
                let tx = blink_number(&js_num(c.x));
                let ty = blink_number(&js_num(c.y));
                let (lx, ly) = (bx as f32, by as f32);
                bounds.add(f64::from(tx + lx), f64::from(ty + ly));
                bounds.add(
                    f64::from(tx + (lx + bw as f32)),
                    f64::from(ty + (ly + bh as f32)),
                );
            }
            None => {
                bounds.add(c.x - node.width / 2.0, c.y - node.height / 2.0);
                bounds.add(c.x + node.width / 2.0, c.y + node.height / 2.0);
            }
        }
        draw_node(&mut dom, nodes_g, &ctx, id, node, i, c);
    }
    // grid: the label helper nodes, after the nodes.
    for (e, (_, helper)) in edges.iter().zip(grid.into_iter().flatten()) {
        let Some((helper, c)) = helper else {
            continue;
        };
        let l = &e.label;
        bounds.add(c.x - l.width / 2.0, c.y - l.height / 2.0);
        bounds.add(c.x + l.width / 2.0, c.y + l.height / 2.0);
        let g = dom.append(nodes_g, "g");
        dom.attr(g, "class", "label edgeLabel")
            .attr(g, "id", helper.clone())
            .attr(
                g,
                "transform",
                format!("translate({}, {})", js_num(c.x), js_num(c.y)),
            );
        let rect = dom.append(g, "rect");
        dom.attr(rect, "width", "0.1").attr(rect, "height", "0.1");
        let label = dom.append(g, "g");
        dom.attr(label, "class", "label")
            .attr(label, "style", "")
            .attr(
                label,
                "transform",
                format!(
                    "translate({}, {})",
                    js_num(-l.width / 2.0),
                    js_num(-l.height / 2.0)
                ),
            );
        dom.append(label, "rect");
        let fo = dom.append(label, "foreignObject");
        dom.num(fo, "width", l.width).num(fo, "height", l.height);
        let div = dom.append(fo, "div");
        dom.attr(div, "xmlns", "http://www.w3.org/1999/xhtml").attr(
            div,
            "style",
            "display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 120px; text-align: center;",
        );
        let span = dom.append(div, "span");
        dom.attr(span, "class", "nodeLabel");
        dom.append_raw(span, l.content.html());
    }
    let mut rendered = Vec::new();
    let mut rendered_nodes = Vec::new();
    for (j, e) in edges.iter().enumerate() {
        let edge_id = format!("{}-{}-{}", nodes[e.from].name, nodes[e.to].name, e.counter);
        let Some(points) = placed.polylines[j].clone() else {
            continue;
        };
        let routed = placed.routed.as_ref().and_then(|r| r[j].as_ref());
        match routed {
            _ if look == "handDrawn" => {}
            Some(r) => r.drawn_points().for_each(|p| bounds.add(p.x, p.y)),
            None => points.iter().for_each(|p| bounds.add(p.x, p.y)),
        }
        let contains = e.kind == RelationshipType::Contains;
        let styles = [
            "fill:none",
            if contains {
                ""
            } else {
                "stroke-dasharray: 10,7"
            },
        ];
        let path = dom.append(edge_paths, "path");
        let class = format!(
            "edge-thickness-normal edge-pattern-{}{} relationshipLine",
            if contains { "solid" } else { "dashed" },
            if look == "handDrawn" {
                " transition"
            } else {
                ""
            }
        );
        let d = match (grid.and_then(|g| g[j].0.as_ref()), routed) {
            (Some(p), _) => p.d.clone(),
            (None, Some(r)) => r.path.d.clone(),
            (None, None) => rounded_path(&points),
        };
        // The hand-drawn look: `rc.path(linePath, { roughness: 0.3 })`, whose
        // outline `getBBox` measures.
        let d = if look == "handDrawn" {
            let mut o = rough::Options::default();
            o.roughness = 0.3;
            o.seed = ctx.seed;
            let shape = rough::path(&d, &o);
            if let Some((bx, by, bw, bh)) = shape.bbox() {
                bounds.add(bx, by);
                bounds.add(f64::from((bx + bw) as f32), f64::from((by + bh) as f32));
            }
            shape.sets.first().map(|s| s.to_path()).unwrap_or_default()
        } else {
            d
        };
        let path_style;
        if look == "handDrawn" {
            path_style = styles.iter().fold(String::new(), |a, s| a + ";" + s);
            dom.attr(path, "d", d.clone())
                .attr(path, "stroke", "#000")
                .attr(path, "stroke-width", "1")
                .attr(path, "fill", "none")
                .attr(path, "id", format!("{id}-{edge_id}"))
                .attr(path, "class", class)
                .attr(path, "style", path_style.clone());
        } else {
            let joined = styles.iter().fold(String::new(), |a, s| a + s + ";");
            let mut style = format!(
                "{joined};{}",
                styles.iter().fold(String::new(), |a, s| a + ";" + s)
            );
            if neo {
                let len = f64::from(crate::flowchart::path_length::total_length(&d));
                let dash = if contains {
                    format!("0 0 {} 0", js_num(len))
                } else {
                    let pairs = (len / 4.0).floor().max(0.0) as usize;
                    format!("0 0 {} 0", vec!["2 2"; pairs].join(" "))
                };
                style = format!("stroke-dasharray: {dash}; stroke-dashoffset: 0;{style}");
            }
            path_style = style.clone();
            dom.attr(path, "d", d.clone())
                .attr(path, "id", format!("{id}-{edge_id}"))
                .attr(path, "class", class)
                .attr(path, "style", style);
        }
        dom.attr(path, "data-edge", "true")
            .attr(path, "data-et", "edge")
            .attr(path, "data-id", edge_id.clone())
            .attr(
                path,
                "data-points",
                elk::base64(
                    match routed {
                        Some(r) => crate::layered::route_path::points_json(&r.route),
                        None => elk::points_json(&points),
                    }
                    .as_bytes(),
                ),
            )
            .attr(path, "data-look", look.to_string());
        if contains {
            dom.attr(
                path,
                "marker-start",
                format!("url(#{id}_requirement-requirement_containsStart)"),
            );
        } else {
            dom.attr(
                path,
                "marker-end",
                format!("url(#{id}_requirement-requirement_arrowEnd)"),
            );
        }
        rendered.push(RenderedEdgePath {
            id: edge_id.clone(),
            data_points: Some(points.iter().map(|p| P::new(p.x, p.y)).collect()),
            d,
            style: path_style,
        });
        rendered_nodes.push(path);
        if let (Some(c), None) = (placed.label_centers[j], grid) {
            bounds.add(c.x - e.label.width / 2.0, c.y - e.label.height / 2.0);
            bounds.add(c.x + e.label.width / 2.0, c.y + e.label.height / 2.0);
            dom.attr(
                label_groups[j],
                "transform",
                format!("translate({}, {})", js_num(c.x), js_num(c.y)),
            );
        }
    }

    // `applyElkLineJumps`, once every edge is drawn.
    if let Some(data) = &placed.data {
        let hops = if grid.is_some() {
            crate::elk::mermaid::line_hops::apply_grid_line_jumps(data, &rendered)
        } else {
            apply_elk_line_jumps(data, &rendered)
        };
        for hop in hops {
            let path = rendered_nodes[hop.path];
            if let Some((s, e)) = hop.dasharray {
                let len = hop_path_length(&hop.d);
                let style = rewrite_dasharray_style(&rendered[hop.path].style, len, s, e);
                dom.attr(path, "style", style);
            }
            dom.attr(path, "d", hop.d);
        }
    }

    // `insertLookDefs`.
    let flood = if theme.name.contains("dark") {
        "#FFFFFF"
    } else {
        "#000000"
    };
    for (fid, size, offset) in [
        (format!("{id}-drop-shadow"), "130%", "4"),
        (format!("{id}-drop-shadow-small"), "150%", "2"),
    ] {
        let defs = dom.append(Dom::ROOT, "defs");
        let f = dom.append(defs, "filter");
        dom.attr(f, "id", fid)
            .attr(f, "height", size)
            .attr(f, "width", size);
        let s = dom.append(f, "feDropShadow");
        dom.attr(s, "dx", offset)
            .attr(s, "dy", offset)
            .attr(s, "stdDeviation", "0")
            .attr(s, "flood-opacity", "0.06")
            .attr(s, "flood-color", flood);
    }
    if theme.get("useGradient").truthy() {
        let g = dom.append(Dom::ROOT, "linearGradient");
        dom.attr(g, "id", format!("{id}-gradient"))
            .attr(g, "gradientUnits", "objectBoundingBox")
            .attr(g, "x1", "0%")
            .attr(g, "y1", "0%")
            .attr(g, "x2", "100%")
            .attr(g, "y2", "0%");
        for (offset, color) in [("0%", "gradientStart"), ("100%", "gradientStop")] {
            let s = dom.append(g, "stop");
            dom.attr(s, "offset", offset)
                .attr(s, "stop-color", theme.s(color))
                .attr(s, "stop-opacity", "1");
        }
    }

    // Title.
    if let Some(title) = diagram.title.as_deref().filter(|t| !t.is_empty()) {
        let margin = number(config.lookup("requirement", "titleTopMargin"), 25.0, 0.0);
        let x = if bounds.empty() {
            0.0
        } else {
            bounds.x0 + (bounds.x1 - bounds.x0) / 2.0
        };
        let text = dom.append(Dom::ROOT, "text");
        let decoded = decode_html(title);
        dom.text(text, decoded.clone())
            .attr(text, "text-anchor", "middle")
            .num(text, "x", x)
            .num(text, "y", -margin)
            .attr(text, "class", "requirementDiagramTitleText");
        // Centred on its advance; the box also covers the glyphs' ink.
        let w = crate::text::arial_bbox_width(&decoded, size);
        let advance = layout_units(arial_width(&decoded, size, FontStyle::Regular));
        let ascent = (1854.0 * size / 2048.0).round();
        let descent = (434.0 * size / 2048.0).round();
        bounds.add(x - advance / 2.0, -margin - ascent);
        bounds.add(x - advance / 2.0 + w, -margin + descent);
    }

    // `setupViewPortForSVG`.
    dom.attr(Dom::ROOT, "class", "requirementDiagram");
    // `getBBox` works in single precision.
    let f32r = |v: f64| f64::from(v as f32);
    let (bx, by, bw, bh) = if bounds.empty() {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        let (x0, y0, x1, y1) = (
            f32r(bounds.x0),
            f32r(bounds.y0),
            f32r(bounds.x1),
            f32r(bounds.y1),
        );
        (x0, y0, f32r(x1 - x0), f32r(y1 - y0))
    };
    let width = bw + VIEW_PADDING * 2.0;
    let height = bh + VIEW_PADDING * 2.0;
    let use_max_width = config
        .lookup("state", "useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    doc::configure_size(&mut dom, js_num(height), js_num(width), use_max_width);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(bx - VIEW_PADDING),
            js_num(by - VIEW_PADDING),
            js_num(width),
            js_num(height)
        ),
    );
    doc::finish(
        dom,
        id,
        "requirement",
        diagram.acc_title.as_deref(),
        diagram.acc_descr.as_deref(),
        css,
    )
}

/// `parseFontSize(...)[0]`.
fn font_size(v: &V) -> Option<f64> {
    match v {
        V::Num(n) => Some(*n),
        V::Str(s) => {
            let digits: String = s
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            digits.parse().ok()
        }
        _ => None,
    }
}

fn number(value: Option<&Value>, default: f64, min: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| *n >= min && *n <= 1_000.0)
        .unwrap_or(default)
}

#[derive(Default)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    any: bool,
}

impl Bounds {
    fn add(&mut self, x: f64, y: f64) {
        if !self.any {
            *self = Bounds {
                x0: x,
                y0: y,
                x1: x,
                y1: y,
                any: true,
            };
            return;
        }
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }

    fn empty(&self) -> bool {
        !self.any
    }
}

fn dagre_geometry(
    direction: Direction,
    nodes: &[GNode],
    edges: &[GEdge],
    node_sep: f64,
    rank_sep: f64,
) -> Geometry {
    let horizontal = direction.is_horizontal();
    let size = |w, h| if horizontal { (h, w) } else { (w, h) };
    let nodes_in_layout: Vec<_> = nodes
        .iter()
        .map(|node| {
            let (width, height) = size(node.w, node.h);
            LayoutNode {
                width,
                height,
                cluster: None,
            }
        })
        .collect();
    let edges_in_layout: Vec<_> = edges
        .iter()
        .filter_map(|edge| {
            let (End::Node(from), End::Node(to)) = (edge.from, edge.to) else {
                return None;
            };
            Some(LayoutEdge {
                from,
                to,
                label: edge.label.map(|(w, h)| size(w, h)),
                min_len: 1,
                rank_only: false,
                from_any: Vec::new(),
                to_any: Vec::new(),
            })
        })
        .collect();
    let layout = layout::layout(
        &nodes_in_layout,
        &edges_in_layout,
        &[],
        &LayoutConfig {
            node_sep,
            rank_sep,
            ..LayoutConfig::default()
        },
    );
    let orient = |p: Point| match direction {
        Direction::TopBottom => p,
        Direction::BottomTop => Point {
            x: p.x,
            y: layout.height - p.y,
        },
        Direction::LeftRight => Point { x: p.y, y: p.x },
        Direction::RightLeft => Point {
            x: layout.height - p.y,
            y: p.x,
        },
    };
    let node_rects: Vec<_> = layout
        .nodes
        .iter()
        .zip(nodes)
        .map(|(point, node)| Rect::around(orient(*point), node.w, node.h))
        .collect();
    let mut label_rects = Vec::with_capacity(edges.len());
    let mut polylines = Vec::with_capacity(edges.len());
    for (edge, route) in edges_in_layout.iter().zip(layout.edges) {
        let from = node_rects[edge.from];
        let to = node_rects[edge.to];
        let mut points: Vec<_> = route.points.into_iter().map(orient).collect();
        if points.len() < 2 {
            let right = from.x + from.w;
            let middle = from.center().y;
            points = vec![
                Point {
                    x: right,
                    y: middle - 8.0,
                },
                Point {
                    x: right + 35.0,
                    y: middle - 8.0,
                },
                Point {
                    x: right + 35.0,
                    y: middle + 8.0,
                },
                Point {
                    x: right,
                    y: middle + 8.0,
                },
            ];
        } else {
            let last = points.len() - 1;
            points[0] = intersect(from, points[1]);
            points[last] = intersect(to, points[last - 1]);
        }
        label_rects.push(edge.label.map(|(w, h)| {
            let (w, h) = size(w, h);
            let center = route.label.map(orient).unwrap_or(points[points.len() / 2]);
            Rect::around(center, w, h)
        }));
        polylines.push(Some(points));
    }
    let (width, height) = if horizontal {
        (layout.height, layout.width)
    } else {
        (layout.width, layout.height)
    };
    let mut bounds = (0.0_f64, 0.0_f64, width, height);
    for rect in label_rects.iter().flatten().chain(&node_rects) {
        bounds = (
            bounds.0.min(rect.x),
            bounds.1.min(rect.y),
            bounds.2.max(rect.x + rect.w),
            bounds.3.max(rect.y + rect.h),
        );
    }
    for point in polylines.iter().flatten().flatten() {
        bounds = (
            bounds.0.min(point.x),
            bounds.1.min(point.y),
            bounds.2.max(point.x),
            bounds.3.max(point.y),
        );
    }
    Geometry {
        node_rects,
        cluster_rects: Vec::new(),
        label_rects,
        polylines,
        bounds,
    }
}

fn intersect(rect: Rect, toward: Point) -> Point {
    let center = rect.center();
    let dx = toward.x - center.x;
    let dy = toward.y - center.y;
    let scale = ((dx.abs() / (rect.w / 2.0)).max(dy.abs() / (rect.h / 2.0))).max(1.0);
    Point {
        x: center.x + dx / scale,
        y: center.y + dy / scale,
    }
}
