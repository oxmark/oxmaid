//! Class diagram to SVG, in Mermaid 12's default `neo` look.
//!
//! Boxes follow Mermaid's `classBox` shape and its `textHelper` (the same
//! sizes, offsets and quirks, such as the box width taking the class name
//! centered but members left aligned), notes its `note` shape, and lollipop
//! interfaces an invisible box around their name. Labels are 14px Arial with
//! a 21px line height, the names in bold. With Mermaid's default ELK layout,
//! the renderer builds the `LayoutData` Mermaid's class database builds, runs
//! the port of Mermaid's ELK glue on it and draws from its result, line hops
//! included; the dagre layouts still use the crate's ELK-style geometry.
//!
//! Mermaid draws the outlines with rough.js, whose control points are
//! random; this renderer uses fixed ones, which draw the same straight lines.

use crate::browser_math::{BrowserMath, BrowserMath64};
use crate::layered::route_path::RoutedEdge;
use std::fmt::Write;

use super::{Class, ClassDiagram, Member, RelationKind};
use crate::config::Value;
use crate::dagre::mermaid::{DagreEdge, DagreItem, DagreRoot};
use crate::dom::{escape_attr, escape_text};
use crate::elk::mermaid::{
    self as elk_mermaid, line_hops, line_jump::rewrite_dasharray_style,
    line_jump::RenderedEdgePath, ElkConfig, LayoutData, OptValue, Outline, Size, TerminalLabelKey,
    P,
};
use crate::elk::{
    self, base64, dist, js, points_json, End, GCluster, GEdge, GNode, Geometry, Graph, Spacing,
};
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::flowchart::Direction;
use crate::layout::Point;
use crate::rough;
use crate::styles::{fill, fill_with, stylesheet, user_styles, StyleOptions};
use crate::svg::{css_color, safe_css_value};
use crate::text::{arial_width, layout_units, svg_text_height, svg_text_width, FontStyle, SvgFont};
use crate::theme::{Theme, V};
use crate::RenderOptions;

use super::svg_text::{self, SvgText};

/// Escapes an attribute value the way `XMLSerializer` does.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape_attr(s, &mut out);
    out
}

/// Mermaid's `class/styles.js` template, as written.
const STYLES: &str = r#"${genColor(options)}
  g.classGroup text {
  fill: ${options.nodeBorder || options.classText};
  stroke: none;
  font-family: ${options.fontFamily};
  font-size: 10px;

  .title {
    font-weight: bolder;
  }

}

  .cluster-label text {
    fill: ${options.titleColor};
  }
  .cluster-label span {
    color: ${options.titleColor};
  }
  .cluster-label span p {
    background-color: transparent;
  }

  .cluster rect {
    fill: ${options.clusterBkg};
    stroke: ${options.clusterBorder};
    stroke-width: 1px;
  }

  .cluster text {
    fill: ${options.titleColor};
  }

  .cluster span {
    color: ${options.titleColor};
  }

.nodeLabel, .edgeLabel {
  color: ${options.classText};
}

.noteLabel .nodeLabel, .noteLabel .edgeLabel {
  color: ${options.noteTextColor};
}
.edgeLabel .label rect {
  fill: ${options.mainBkg};
}
.label text {
  fill: ${options.classText};
}

.labelBkg {
  background: ${options.mainBkg};
}
.edgeLabel .label span {
  background: ${options.mainBkg};
}

.classTitle {
  font-weight: bolder;
}
.node rect,
  .node circle,
  .node ellipse,
  .node polygon,
  .node path {
    fill: ${options.mainBkg};
    stroke: ${options.nodeBorder};
    stroke-width: ${options.strokeWidth};
  }


.divider {
  stroke: ${options.nodeBorder};
  stroke-width: 1;
}

g.clickable {
  cursor: pointer;
}

g.classGroup rect {
  fill: ${options.mainBkg};
  stroke: ${options.nodeBorder};
}

g.classGroup line {
  stroke: ${options.nodeBorder};
  stroke-width: 1;
}

.classLabel .box {
  stroke: none;
  stroke-width: 0;
  fill: ${options.mainBkg};
  opacity: 0.5;
}

.classLabel .label {
  fill: ${options.nodeBorder};
  font-size: 10px;
}

.relation {
  stroke: ${options.lineColor};
  stroke-width: ${options.strokeWidth};
  fill: none;
}

.dashed-line{
  stroke-dasharray: 3;
}

.dotted-line{
  stroke-dasharray: 1 2;
}

[id$="-compositionStart"], .composition {
  fill: ${options.lineColor} !important;
  stroke: ${options.lineColor} !important;
  stroke-width: 1;
}

[id$="-compositionEnd"], .composition {
  fill: ${options.lineColor} !important;
  stroke: ${options.lineColor} !important;
  stroke-width: 1;
}

[id$="-dependencyStart"], .dependency {
  fill: ${options.lineColor} !important;
  stroke: ${options.lineColor} !important;
  stroke-width: 1;
}

[id$="-dependencyEnd"], .dependency {
  fill: ${options.lineColor} !important;
  stroke: ${options.lineColor} !important;
  stroke-width: 1;
}

[id$="-extensionStart"], .extension {
  fill: transparent !important;
  stroke: ${options.lineColor} !important;
  stroke-width: 1;
}

[id$="-extensionEnd"], .extension {
  fill: transparent !important;
  stroke: ${options.lineColor} !important;
  stroke-width: 1;
}

[id$="-aggregationStart"], .aggregation {
  fill: transparent !important;
  stroke: ${options.lineColor} !important;
  stroke-width: 1;
}

[id$="-aggregationEnd"], .aggregation {
  fill: transparent !important;
  stroke: ${options.lineColor} !important;
  stroke-width: 1;
}

[id$="-lollipopStart"], .lollipop {
  fill: ${options.mainBkg} !important;
  stroke: ${options.lineColor} !important;
  stroke-width: 1;
}

[id$="-lollipopEnd"], .lollipop {
  fill: ${options.mainBkg} !important;
  stroke: ${options.lineColor} !important;
  stroke-width: 1;
}

.edgeTerminals {
  font-size: 11px;
  line-height: initial;
}

.classTitleText {
  text-anchor: middle;
  font-size: 18px;
  fill: ${options.textColor};
}

.edgeLabel[data-look="neo"] {
  background-color: ${options.edgeLabelBackground};
  p {
    background-color: ${options.edgeLabelBackground};
  }
  rect {
    opacity: 0.5;
    background-color: ${options.edgeLabelBackground};
    fill: ${options.edgeLabelBackground};
  }
  text-align: center;
}
  ${getIconStyles()}
"#;

/// One slot of `genColor` in `class/styles.js`.
const COLOR_RULES: &str = r#"

    [data-look="${look}"][data-color-id="color-${i}"].node .outer-path path {
      stroke: ${borderColor};
      ${fill}
    }

    [data-look="${look}"][data-color-id="color-${i}"].node .divider path {
      stroke: ${borderColor};
    }
    "#;

/// `getIconStyles()` of `globalStyles.ts`.
const ICON_STYLES: &str = r#"
  /* Font Awesome icon styling - consolidated */
  .label-icon {
    display: inline-block;
    height: 1em;
    overflow: visible;
    vertical-align: -0.125em;
  }
  
  .node .label-icon path {
    fill: currentColor;
    stroke: revert;
    stroke-width: revert;
  }
"#;
const MARKERS: &str = include_str!("neo_markers.svg");

const FONT_SIZE: f64 = 14.0;
const LINE_HEIGHT: f64 = 21.0;
/// Cardinalities (`.edgeTerminals`) are 11px.
const TERMINAL_FONT_SIZE: f64 = 11.0;
const TERMINAL_HEIGHT: f64 = 16.5;
/// `class.padding`.
const PADDING: f64 = 12.0;
/// Notes wider than this get a fixed-width `display: table` div.
const NOTE_WRAP: f64 = 120.0;
const NOTE_PADDING: f64 = 6.0;
/// Mermaid's padding around the drawing in the `viewBox`.
const VIEW_PADDING: f64 = 8.0;

/// What the drawing reads from the configuration and the theme.
struct Ctx {
    look: String,
    main_bkg: String,
    node_border: String,
    note_bkg: String,
    note_border: String,
    /// Dividers get `neo-line` in the neo look without gradients.
    neo_line: bool,
    /// `handDrawnSeed`, the seed of rough.js.
    seed: i32,
}

impl Ctx {
    fn new(theme: &Theme, look: &str, seed: i32) -> Self {
        Ctx {
            seed,
            look: look.to_string(),
            main_bkg: theme.s("mainBkg"),
            node_border: theme.s("nodeBorder"),
            note_bkg: theme.s("noteBkgColor"),
            note_border: theme.s("noteBorderColor"),
            neo_line: look == "neo" && !theme.get("useGradient").truthy(),
        }
    }
}

fn palette(theme: &Theme, name: &str) -> Vec<String> {
    match theme.get(name) {
        V::Arr(items) => items.iter().map(V::to_js_string).collect(),
        _ => Vec::new(),
    }
}

/// Whether the theme colors classes by slot (`isColorTheme`).
fn color_theme(theme: &Theme) -> bool {
    matches!(theme.name.as_str(), "redux-color" | "redux-dark-color")
        && !palette(theme, "borderColorArray").is_empty()
}

/// `safeLook`: a look that is safe in a selector, else `classic`.
fn safe_look(look: &str) -> &str {
    if !look.is_empty()
        && look
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        look
    } else {
        "classic"
    }
}

/// The class diagram's own rules: `genColor`, then `getStyles`.
fn diagram_css(theme: &Theme, o: &StyleOptions, look: &str) -> String {
    let border = palette(theme, "borderColorArray");
    let bkg = palette(theme, "bkgColorArray");
    let mut colors = String::new();
    if color_theme(theme) {
        for i in 0..border.len().min(64) {
            let fill_decl = if bkg.is_empty() {
                String::new()
            } else {
                format!("fill: {};", bkg[i % bkg.len()])
            };
            colors.push_str(&fill_with(COLOR_RULES, &mut |e| match e {
                "look" => safe_look(look).to_string(),
                "i" => i.to_string(),
                "borderColor" => border[i % border.len()].clone(),
                "fill" => fill_decl.clone(),
                e => panic!("class color rule {e}"),
            }));
        }
    }
    fill(STYLES, o, &mut |e| match e {
        "genColor(options)" => colors.clone(),
        "getIconStyles()" => ICON_STYLES.to_string(),
        "options.nodeBorder || options.classText" => {
            let v = theme.get("nodeBorder");
            if v.truthy() {
                v.to_js_string()
            } else {
                theme.s("classText")
            }
        }
        e => panic!("class style {e}"),
    })
}

// ---------------------------------------------------------------------------
// Labels

/// A measured one-line label.
#[derive(Debug, Clone, Default)]
struct Label {
    html: String,
    width: f64,
    height: f64,
    lines: usize,
    /// The label as SVG text, when HTML labels are off.
    svg: Option<SvgText>,
}

impl Label {
    /// Top of a class text item relative to its anchor: Mermaid's `addText`
    /// centers the first line, not the whole block, on it.
    fn top(&self) -> f64 {
        -self.height / (2.0 * self.lines.max(1) as f64)
    }

    /// Left of the ink box, relative to where the text starts.
    fn ink_x(&self) -> f64 {
        self.svg.as_ref().map_or(0.0, |t| t.left)
    }

    /// Top of the ink box, relative to the label's origin.
    fn ink_top(&self) -> f64 {
        self.svg.as_ref().map_or(0.0, |t| t.top)
    }
}

/// `getBBox` of a centered (`text-anchor="middle"`) SVG text label, in
/// single precision: (x, y, width, height).
fn text_bbox(t: &SvgText) -> (f64, f64, f64, f64) {
    let f = |v: f64| f64::from(v as f32);
    (
        f(-t.advance / 2.0 + t.left),
        f(t.top),
        f(t.width),
        f(t.height),
    )
}

/// A label as SVG text (`createText` with `useHtmlLabels` off).
fn svg_label(text: &str, size: f64, bold: bool) -> Label {
    let shown = shown_text(text);
    let mut lines = Vec::new();
    for line in shown.split('\n') {
        let mut words = Vec::new();
        for seg in parse_markdown(line.trim()) {
            if let Seg::Text(t, style) = seg {
                words.extend(
                    t.split(' ')
                        .filter(|w| !w.is_empty())
                        .map(|w| (w.to_string(), style)),
                );
            }
        }
        lines.push(words);
    }
    let t = svg_text::layout(lines, size, bold);
    Label {
        html: String::new(),
        width: t.width,
        height: t.height,
        lines: t.lines.len().max(1),
        svg: Some(t),
    }
}

/// Mermaid's placeholders for `#name;` entities, back to entities.
fn decode_placeholders(s: &str) -> String {
    s.replace("\u{FB02}\u{B0}\u{B0}", "&#")
        .replace("\u{FB02}\u{B0}", "&")
        .replace("\u{B6}\u{DF}", ";")
}

/// Decodes the character references the browser would show.
fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let decoded = rest[1..].find(';').and_then(|e| {
            let name = &rest[1..1 + e];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ if name.starts_with("#x") || name.starts_with("#X") => {
                    u32::from_str_radix(&name[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if name.starts_with('#') => name[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            c.map(|c| (c, e + 2))
        });
        match decoded {
            Some((c, n)) => {
                out.push(c);
                rest = &rest[n..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text a Markdown label shows: backslash escapes of punctuation are
/// dropped, character references decoded.
fn shown_text(text: &str) -> String {
    let text = decode_placeholders(text);
    let mut out = String::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\\' && it.peek().is_some_and(|n| n.is_ascii_punctuation()) {
            continue;
        }
        out.push(c);
    }
    decode_entities(&out)
}

fn label(text: &str, style: FontStyle, font_size: f64, line_height: f64) -> Label {
    let shown = shown_text(text);
    if shown.is_empty() {
        return Label::default();
    }
    // Markdown turns each source line into a `<br>`-separated line, with
    // the indentation dropped.
    let mut html = String::with_capacity(shown.len());
    let mut width = 0f64;
    let mut lines = 0usize;
    for line in shown.split('\n') {
        let line = line.trim();
        if lines > 0 {
            html.push_str("<br>");
        }
        // `*italic*`, `**bold**` and their `_` forms become tags.
        let mut w = 0.0;
        for seg in parse_markdown(line) {
            match seg {
                Seg::Text(t, s) => {
                    escape_text(&t, &mut html);
                    let s = if s == FontStyle::Regular { style } else { s };
                    // Chromium rounds each text node up to its layout unit.
                    w += layout_units(arial_width(&t, font_size, s));
                }
                Seg::Tag(t) => html.push_str(&t),
                Seg::Break => html.push_str("<br>"),
            }
        }
        width = width.max(w);
        lines += 1;
    }
    Label {
        html,
        width,
        height: line_height * lines as f64,
        lines,
        svg: None,
    }
}

thread_local! {
    /// The theme's `fontSize`, which HTML labels inherit, set for the
    /// duration of a render.
    static THEME_FONT_SIZE: std::cell::Cell<f64> = const { std::cell::Cell::new(FONT_SIZE) };
}

fn text_label(text: &str, style: FontStyle) -> Label {
    let size = THEME_FONT_SIZE.with(std::cell::Cell::get);
    label(text, style, size, size * 1.5)
}

/// Mermaid's `calculateTextWidth` with the configuration's font: the larger
/// of `sans-serif` and the configured family, whose default ends with a
/// semicolon that invalidates the inline style, so the text falls back to the
/// page's serif font.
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

/// `max-width` Mermaid gives a class label: its estimated width plus 50.
fn max_width(text: &str) -> f64 {
    calculate_text_width(text, 16.0) + 50.0
}

// ---------------------------------------------------------------------------
// Styles

/// A class's `style` / `classDef` declarations, `(property, value)`, with
/// unsafe values dropped.
fn class_styles(c: &Class) -> Vec<(String, String)> {
    c.styles
        .iter()
        .filter_map(|s| {
            let (k, v) = s.split_once(':')?;
            let k = k.trim();
            if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return None;
            }
            let v = v.trim().trim_end_matches("!important").trim();
            Some((k.to_string(), safe_css_value(v)?.to_string()))
        })
        .collect()
}

fn style_string(props: &[(String, String)]) -> String {
    props
        .iter()
        .map(|(k, v)| format!("{k}:{v}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// Label properties (`color`, `font-*`, `text-*`), as `styles2String` sorts
/// them.
fn prop<'a>(props: &'a [(String, String)], key: &str) -> Option<&'a str> {
    props
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// `#id .Class>*{...}` rules for classes with styles.
fn class_css(d: &ClassDiagram, html: bool) -> String {
    let mut out = String::new();
    for c in &d.classes {
        if c.styles.is_empty()
            || !c
                .id
                .chars()
                .all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '_')
        {
            continue;
        }
        let decls: String = class_styles(c)
            .iter()
            .map(|(k, v)| format!("{k}:{} !important;", css_color(v)))
            .collect();
        if decls.is_empty() {
            continue;
        }
        let elements: &[&str] = if html {
            &["> *", "span"]
        } else {
            &["rect", "polygon", "ellipse", "circle", "path"]
        };
        for e in elements {
            let _ = write!(out, ".{} {e} {{ {decls} }}", c.id);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Outlines

/// The rough.js options of Mermaid's `userNodeOverrides(node, {})`, with no
/// roughness and a solid fill outside the hand-drawn look.
fn rough_options(hand_drawn: bool, stroke: &str, seed: i32) -> rough::Options {
    let mut o = if hand_drawn {
        rough::Options::mermaid_node(1.3, seed)
    } else {
        rough::Options::mermaid_classic(1.3, seed)
    };
    o.stroke = stroke != "none";
    o
}

/// `createRoundedRectPathD(x, y, w, h, 0)`.
fn square_rect_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let (l, t, r, b) = (js(x), js(y), js(x + w), js(y + h));
    format!(
        "M {l} {t} H {r} A 0 0 0 0 1 {r} {t} V {b} A 0 0 0 0 1 {r} {b} H {l} A 0 0 0 0 1 {l} {b} V {t} A 0 0 0 0 1 {l} {t} Z"
    )
}

/// The `d` of `rc.line` (a single stroke set).
fn rough_line(out: &mut String, a: Point, b: Point, options: &rough::Options) {
    let shape = rough::line(a.x, a.y, b.x, b.y, options);
    if let Some(set) = shape.sets.first() {
        out.push_str(&set.to_path());
    }
}

/// Paint of an outline: fill, stroke, stroke width and dash array.
struct Paint {
    fill: String,
    stroke: String,
    width: String,
    dash: String,
    style: String,
    /// No inline style on the hand-drawn outline.
    bare: bool,
}

impl Paint {
    fn new(props: &[(String, String)], fill: &str, stroke: &str, style: String) -> Self {
        Paint {
            fill: prop(props, "fill").unwrap_or(fill).to_string(),
            stroke: prop(props, "stroke").unwrap_or(stroke).to_string(),
            width: prop(props, "stroke-width")
                .map(|w| w.trim_end_matches("px").to_string())
                .unwrap_or_else(|| "1.3".into()),
            dash: prop(props, "stroke-dasharray").unwrap_or("0 0").to_string(),
            style,
            bare: false,
        }
    }
}

/// The background and the rough outline of a box (`rc.rectangle`).
#[allow(clippy::too_many_arguments)]
fn rough_rect(
    out: &mut String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    p: &Paint,
    hand_drawn: bool,
    seed: i32,
) {
    let shape = rough::rectangle(x, y, w, h, &rough_options(hand_drawn, &p.stroke, seed));
    write_rough_sets(out, &shape, p, hand_drawn);
}

/// The sets of a rough.js box, as Mermaid inserts them.
fn write_rough_sets(out: &mut String, shape: &rough::Drawable, p: &Paint, hand_drawn: bool) {
    for set in &shape.sets {
        let d = set.to_path();
        match set.kind {
            // A hachure fill: strokes in the fill color, unstyled.
            rough::SetKind::FillSketch => {
                let _ = write!(
                    out,
                    r#"<path d="{d}" stroke="{}" stroke-width="1.5" fill="none" stroke-dasharray="0 0"></path>"#,
                    esc(&p.fill),
                );
            }
            rough::SetKind::FillPath => {
                let _ = write!(
                    out,
                    r#"<path d="{d}" stroke="none" stroke-width="0" fill="{}" style="{}"></path>"#,
                    esc(&p.fill),
                    esc(&p.style)
                );
            }
            rough::SetKind::Path => {
                let _ = write!(
                    out,
                    r#"<path d="{d}" stroke="{}" stroke-width="{}" fill="none" stroke-dasharray="{}""#,
                    esc(&p.stroke),
                    esc(&p.width),
                    esc(&p.dash),
                );
                // A hand-drawn note keeps rough.js' bare outline.
                if !(hand_drawn && p.bare) {
                    let _ = write!(out, r#" style="{}""#, esc(&p.style));
                }
                out.push_str("></path>");
            }
        }
    }
}

/// A class box in the hand-drawn look: its rough outline and dividers, and
/// the box `getBBox` gives the node, which Mermaid lays out with.
struct HdBox {
    rect: rough::Drawable,
    dividers: Vec<rough::Drawable>,
    /// `(x, y, width, height)`, relative to the node's center.
    bbox: (f64, f64, f64, f64),
}

fn hd_box(c: &Class, b: &ClassBox, ctx: &Ctx) -> HdBox {
    let props = class_styles(c);
    let stroke = prop(&props, "stroke").unwrap_or(&ctx.node_border);
    let options = rough_options(true, stroke, ctx.seed);
    let rect = rough::rectangle(b.rx, b.ry, b.w, b.h, &options);
    let r = rect.bbox().unwrap_or((b.rx, b.ry, b.w, b.h));
    // The dividers span the outline's measured box.
    let dividers: Vec<rough::Drawable> = b
        .dividers
        .iter()
        .map(|&y| rough::line(r.0, y, r.0 + r.2, y + 0.001, &options))
        .collect();
    // The node group: the outline's group, the text groups, then each
    // divider's.
    let mut bbox = rough::RectF::from_f64(r);
    for (g, t) in b.group_boxes.iter().zip(b.groups) {
        if let Some(g) = g {
            let (dx, dy) = (t.0 as f32, t.1 as f32);
            bbox = bbox.union(rough::RectF::from_bounds(
                g.x0 as f32 + dx,
                g.y0 as f32 + dy,
                g.x1 as f32 + dx,
                g.y1 as f32 + dy,
            ));
        }
    }
    for d in &dividers {
        if let Some(b) = d.bbox() {
            bbox = bbox.union(rough::RectF::from_f64(b));
        }
    }
    HdBox {
        rect,
        dividers,
        bbox: bbox.to_f64(),
    }
}

// ---------------------------------------------------------------------------
// Class boxes

/// `v` as a single-precision float, the way Chromium stores geometry.
fn f32r(v: f64) -> f64 {
    v as f32 as f64
}

/// A bounding box as `getBBox` computes it, in single precision.
#[derive(Debug, Clone, Copy, Default)]
struct Box32 {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Box32 {
    fn union(self, o: Box32) -> Box32 {
        Box32 {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    fn shift(self, dx: f64, dy: f64) -> Box32 {
        Box32 {
            x0: f32r(self.x0 + dx),
            y0: f32r(self.y0 + dy),
            x1: f32r(self.x1 + dx),
            y1: f32r(self.y1 + dy),
        }
    }

    fn width(self) -> f64 {
        f32r(self.x1 - self.x0)
    }

    fn height(self) -> f64 {
        f32r(self.y1 - self.y0)
    }
}

/// A class box, laid out the way `textHelper` and `classBox` do it.
struct ClassBox {
    annotation: Option<Label>,
    name: Label,
    members: Vec<(Label, &'static str, String)>,
    methods: Vec<(Label, &'static str, String)>,
    /// Size of the outline.
    w: f64,
    h: f64,
    /// Top left corner of the outline, relative to the center.
    rx: f64,
    ry: f64,
    /// Group translations: annotation, name, members, methods.
    groups: [(f64, f64); 4],
    /// `getBBox` of each group, in its own coordinates.
    group_boxes: [Option<Box32>; 4],
    dividers: Vec<f64>,
}

fn classifier_style(m: &Member) -> &'static str {
    match m.classifier.as_str() {
        "*" => "font-style:italic;",
        "$" => "text-decoration:underline;",
        _ => "",
    }
}

fn member_labels(ms: &[Member], html: bool) -> Vec<(Label, &'static str, String)> {
    ms.iter()
        .map(|m| {
            let css = classifier_style(m);
            let style = if m.classifier == "*" {
                FontStyle::Italic
            } else {
                FontStyle::Regular
            };
            let l = if html {
                text_label(&m.text, style)
            } else {
                // The tspans' own `font-style: normal` wins over the
                // classifier's italic.
                svg_label(&m.text, FONT_SIZE, false)
            };
            (l, css, m.text.clone())
        })
        .collect()
}

fn class_box(c: &Class, hide_empty: bool, html: bool) -> ClassBox {
    const GAP: f64 = PADDING;
    // SVG text items are 3px apart.
    let pad = if html { 0.0 } else { 3.0 };
    let annotation = c.annotations.first().map(|a| {
        let text = format!("«{a}»");
        if html {
            text_label(&text, FontStyle::Regular)
        } else {
            svg_label(&text, FONT_SIZE, false)
        }
    });
    let name = if html {
        text_label(&c.text, FontStyle::Bold)
    } else {
        svg_label(&c.text, FONT_SIZE, true)
    };
    let members = member_labels(&c.members, html);
    let methods = member_labels(&c.methods, html);

    // textHelper, with `getBBox`'s single precision: a box maps through a
    // translation corner by corner, and a union keeps float edges.
    let item = |l: &Label, ty: f64| -> Box32 {
        let (x0, y0) = (f32r(l.ink_x()), f32r(l.ink_top()));
        let (x1, y1) = (f32r(x0 + f32r(l.width)), f32r(y0 + f32r(l.height)));
        Box32 {
            x0,
            y0: f32r(y0 + ty),
            x1,
            y1: f32r(y1 + ty),
        }
    };
    let stack = |items: &[(Label, &'static str, String)]| -> Option<Box32> {
        let mut y = 0.0;
        let mut out: Option<Box32> = None;
        for (l, _, _) in items {
            let r = item(l, l.top() + y);
            out = Some(out.map_or(r, |o| o.union(r)));
            y += f32r(l.height) + pad;
        }
        out
    };
    let annotation_box = annotation.as_ref().map(|a| item(a, a.top()));
    let name_box = item(&name, name.top());
    let members_box = stack(&members);
    let methods_box = stack(&methods);
    let ah = annotation_box.map_or(0.0, |r| r.height());
    let lh = name_box.height();
    let members_h = members_box.map_or(0.0, |r| r.height());
    let mh = if members_h <= 0.0 {
        GAP / 2.0
    } else {
        members_h
    };
    let members_y = ah + lh + GAP * 2.0;
    let methods_y = ah + lh + mh + GAP * 4.0;
    let mut bb: Option<Box32> = None;
    let placed = [
        annotation_box.map(|r| r.shift(-r.width() / 2.0, 0.0)),
        Some(name_box.shift(-name_box.width() / 2.0, ah)),
        members_box.map(|r| r.shift(0.0, members_y)),
        methods_box.map(|r| r.shift(0.0, methods_y)),
    ];
    for r in placed.into_iter().flatten() {
        bb = Some(bb.map_or(r, |b| b.union(r)));
    }
    let bb = bb.unwrap_or_default();
    let w = bb.width();
    let mut h = bb.height();

    // classBox.
    let none = c.members.is_empty() && c.methods.is_empty();
    let extra = none && !hide_empty;
    if none {
        h += GAP;
    } else if !c.members.is_empty() && c.methods.is_empty() {
        h += GAP * 2.0;
    }
    let x = -w / 2.0;
    let y = -h / 2.0;
    let extra_height = if extra {
        PADDING * 2.0
    } else if none {
        -PADDING
    } else {
        0.0
    };
    let shift = if extra {
        PADDING
    } else if none {
        -PADDING / 2.0
    } else {
        0.0
    };
    let rx = x - PADDING;
    let ry = y - PADDING - shift;
    let rw = w + 2.0 * PADDING;
    let rh = h + 2.0 * PADDING + extra_height;
    let cut = if extra { PADDING / 2.0 } else { 0.0 };
    let ah_b = ah - cut;
    let lh_b = lh - cut;
    let mh_b = members_h - cut;
    let base = y + PADDING - shift;
    let mut ty = [0.0, ah + base, members_y + base, 0.0];
    ty[0] = base;
    ty[3] = ah_b + lh_b + mh_b.max(GAP / 2.0) + y + GAP * 4.0 + PADDING;
    if none && hide_empty {
        ty = [
            if c.annotations.is_empty() { 0.0 } else { -GAP },
            ah - if c.annotations.is_empty() { 0.0 } else { GAP },
            members_y,
            methods_y,
        ];
    }
    if !html {
        // "Fix so non html labels are better centered."
        for t in &mut ty {
            *t -= 4.0;
        }
    }
    let groups = [
        (-annotation.as_ref().map_or(0.0, |a| a.width) / 2.0, ty[0]),
        (-name.width / 2.0, ty[1]),
        (x, ty[2]),
        (x, ty[3]),
    ];
    let mut dividers = Vec::new();
    if !none || extra {
        dividers.push(ah_b + lh_b + y + PADDING);
        dividers.push(ah_b + lh_b + mh_b + y + GAP * 2.0 + PADDING);
    }
    ClassBox {
        annotation,
        name,
        members,
        methods,
        w: rw,
        h: rh,
        rx,
        ry,
        groups,
        group_boxes: [annotation_box, Some(name_box), members_box, methods_box],
        dividers,
    }
}

/// `svg_fill` is the class's text color as SVG text takes it, which only
/// the name's tspans get.
fn write_text_item(
    out: &mut String,
    l: &Label,
    css: &str,
    y: f64,
    raw: &str,
    span_style: &str,
    svg_fill: &str,
) {
    if let Some(t) = &l.svg {
        // The class name's tspans lose their weight to `font-weight: bolder`.
        let bold = css.contains("bolder");
        let _ = write!(
            out,
            r#"<g class="label" style="{}" transform="translate(0,{})"><g><rect class="background" style="stroke: none"></rect><text y="-10.1" style="">{}</text></g></g>"#,
            esc(css),
            js(y),
            svg_text::tspans(
                t,
                false,
                if bold { "" } else { "normal" },
                bold.then_some(""),
                (bold && !svg_fill.is_empty()).then_some(svg_fill)
            )
        );
        return;
    }
    let _ = write!(
        out,
        r#"<g class="label" style="{}" transform="translate(0,{})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5; max-width: {}px; text-align: center;"><span class="nodeLabel markdown-node-label" style="{}"><p>{}</p></span></div></foreignObject></g>"#,
        esc(css),
        js(y),
        js(l.width),
        js(l.height),
        js(max_width(raw)),
        esc(span_style),
        l.html
    );
}

#[allow(clippy::too_many_arguments)]
fn write_class(
    out: &mut String,
    id: &str,
    c: &Class,
    b: &ClassBox,
    hd: Option<&HdBox>,
    color: Option<usize>,
    ctx: &Ctx,
    center: Point,
) {
    let look = ctx.look.as_str();
    let color_attr = color
        .map(|k| format!(r#" data-color-id="color-{k}""#))
        .unwrap_or_default();
    let props = class_styles(c);
    let styles = style_string(&props);
    let span_style = styles.clone();
    let svg_fill = class_styles(c)
        .iter()
        .filter(|(k, _)| k == "color")
        .map(|(_, v)| format!("fill:{v}"))
        .collect::<Vec<_>>()
        .join(";");
    let mut classes = format!(
        "{} {}",
        if look == "handDrawn" {
            "rough-node"
        } else {
            "node"
        },
        c.css_classes
    );
    if c.have_callback {
        classes.push_str("  clickable");
    }
    let title = c
        .tooltip
        .as_deref()
        .map(|t| format!(r#" title="{}""#, esc(t)))
        .unwrap_or_default();
    let transform = format!(r#"translate({}, {})"#, js(center.x), js(center.y));
    let link = c.link.as_deref().and_then(crate::flowchart::format_url);
    match &link {
        Some(link) => {
            let _ = write!(
                out,
                r#"<a xlink:href="{}" data-look="{}" transform="{transform}"><g class="{}" id="{id}-{}"{color_attr}{title}>"#,
                esc(link),
                esc(look),
                esc(&classes),
                esc(&c.dom_id),
            );
        }
        None => {
            let _ = write!(
                out,
                r#"<g class="{}" id="{id}-{}"{color_attr} data-look="{}"{title} transform="{transform}">"#,
                esc(&classes),
                esc(&c.dom_id),
                esc(look),
            );
        }
    }
    let paint = Paint::new(&props, &ctx.main_bkg, &ctx.node_border, styles.clone());
    out.push_str(r#"<g class="basic label-container outer-path">"#);
    match hd {
        Some(hd) => write_rough_sets(out, &hd.rect, &paint, true),
        None => rough_rect(
            out,
            b.rx,
            b.ry,
            b.w,
            b.h,
            &paint,
            ctx.look == "handDrawn",
            ctx.seed,
        ),
    }
    out.push_str("</g>");
    let group = |out: &mut String, class: &str, k: usize| {
        let _ = write!(
            out,
            r#"<g class="{class} text" transform="translate({}, {})">"#,
            js(b.groups[k].0),
            js(b.groups[k].1)
        );
    };
    group(out, "annotation-group", 0);
    if let (Some(a), Some(raw)) = (&b.annotation, c.annotations.first()) {
        write_text_item(out, a, "", a.top(), &format!("«{raw}»"), &span_style, "");
    }
    out.push_str("</g>");
    group(out, "label-group", 1);
    write_text_item(
        out,
        &b.name,
        "font-weight: bolder",
        b.name.top(),
        &c.text,
        &span_style,
        &svg_fill,
    );
    out.push_str("</g>");
    for (k, (class, items)) in [("members-group", &b.members), ("methods-group", &b.methods)]
        .into_iter()
        .enumerate()
    {
        group(out, class, k + 2);
        let mut y = 0.0;
        for (l, css, raw) in items {
            write_text_item(out, l, css, l.top() + y, raw, &span_style, "");
            y += l.height + if l.svg.is_some() { 3.0 } else { 0.0 };
        }
        out.push_str("</g>");
    }
    for (k, &y) in b.dividers.iter().enumerate() {
        let _ = write!(
            out,
            r#"<g class="divider{}" style="{}"><path d=""#,
            if ctx.neo_line { " neo-line" } else { "" },
            esc(&styles)
        );
        match hd {
            Some(hd) => {
                if let Some(d) = hd.dividers[k].sets.first() {
                    out.push_str(&d.to_path());
                }
            }
            None => rough_line(
                out,
                Point { x: b.rx, y },
                Point {
                    x: b.rx + b.w,
                    y: y + 0.001,
                },
                &rough_options(ctx.look == "handDrawn", &paint.stroke, ctx.seed),
            ),
        }
        let _ = write!(
            out,
            r#"" stroke="{}" stroke-width="{}" fill="none" stroke-dasharray="{}" style="{}"></path></g>"#,
            esc(&paint.stroke),
            esc(&paint.width),
            esc(&paint.dash),
            esc(&styles)
        );
    }
    out.push_str("</g>");
    if link.is_some() {
        out.push_str("</a>");
    }
}

// ---------------------------------------------------------------------------
// Links

fn marker(kind: RelationKind) -> &'static str {
    match kind {
        RelationKind::Aggregation => "aggregation",
        RelationKind::Extension => "extension",
        RelationKind::Composition => "composition",
        RelationKind::Dependency => "dependency",
        RelationKind::Lollipop => "lollipop",
    }
}

/// `markerOffsets`: the line stops short of a marker by this much.
fn marker_offset(kind: Option<RelationKind>) -> f64 {
    match kind {
        Some(RelationKind::Dependency) => 6.0,
        Some(RelationKind::Lollipop) => 13.5,
        Some(_) => 17.25,
        None => 0.0,
    }
}

/// Moves `p` by `by` towards `toward`.
fn toward(p: Point, to: Point, by: f64) -> Point {
    let l = dist(p, to);
    if l < 1e-9 {
        return p;
    }
    Point {
        x: p.x + (to.x - p.x) / l * by,
        y: p.y + (to.y - p.y) / l * by,
    }
}

/// The point `d` along a polyline (`calculatePoint`).
fn point_along(pts: &[Point], d: f64) -> Point {
    let mut left = d;
    for w in pts.windows(2) {
        let l = dist(w[0], w[1]);
        if l >= left {
            return toward(w[0], w[1], left);
        }
        left -= l;
    }
    pts.last().copied().unwrap_or_default()
}

/// Where a cardinality goes (`calcTerminalLabelPosition`, with the 10px
/// marker allowance Mermaid always applies).
fn terminal_position(pts: &[Point], at_start: bool) -> Point {
    let mut pts = pts.to_vec();
    if !at_start {
        pts.reverse();
    }
    let center = point_along(&pts, 35.0);
    let d = 15.0;
    let p0 = pts[0];
    let a = (p0.y - center.y).browser_atan2(p0.x - center.x);
    Point {
        x: a.browser_sin() * d + (p0.x + center.x) / 2.0,
        y: -a.browser_cos() * d + (p0.y + center.y) / 2.0,
    }
}

/// `calcTerminalLabelPosition` for `start_right` and `end_left`, with the
/// 10px marker allowance (`arrowTypeStart` is never empty).
fn calc_terminal_label_position(points: &[Point], at_start: bool) -> Option<Point> {
    let mut pts = points.to_vec();
    if !at_start {
        pts.reverse();
    }
    let center = crate::dagre::mermaid::calculate_point(&pts, 35.0)?;
    let d = 15.0;
    let p0 = pts[0];
    let a = (p0.y - center.y).browser_atan2(p0.x - center.x);
    Some(Point {
        x: a.browser_sin() * d + (p0.x + center.x) / 2.0,
        y: -a.browser_cos() * d + (p0.y + center.y) / 2.0,
    })
}

fn dash_array(len: f64, dashed: bool) -> String {
    if dashed {
        let pairs = (len / 4.0).floor().max(0.0) as usize;
        format!("0 0 {} 0", vec!["2 2"; pairs].join(" "))
    } else {
        format!("0 0 {} 0", js(len))
    }
}

/// A link as drawn: id, ends, markers and labels.
struct Link {
    id: String,
    from: usize,
    to: usize,
    start: Option<RelationKind>,
    end: Option<RelationKind>,
    pattern: &'static str,
    style: &'static str,
    /// The style a hand-drawn link gets instead.
    hd_style: &'static str,
    label: Option<Label>,
    start_label: Option<(Label, usize)>,
    end_label: Option<(Label, usize)>,
    /// The relation drawn, for relation links.
    rel: Option<usize>,
}

// ---------------------------------------------------------------------------
// Link paths: Mermaid's `generateRoundedPath`.

/// `getTotalLength()` of a path made of `M`, `L` and `Q` commands, as
/// Chromium measures it: in single precision, quadratics turned into
/// cubics, and cubics split in halves until their control polygon is as
/// long as their chord (Blink's `PathTraversalState`).
fn path_length(d: &str) -> f64 {
    type P = (f32, f32);
    fn dist(a: P, b: P) -> f32 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        f64::from(dx).hypot(f64::from(dy)) as f32
    }
    fn mid(a: P, b: P) -> P {
        ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
    }
    fn cubic(c: [P; 4]) -> f32 {
        let dot = |p: P| f64::from(p.0 * p.0 + p.1 * p.1);
        let scale = (dot(c[0]) + dot(c[1]) + dot(c[2]) + dot(c[3])) / 16.0;
        if scale < 1e-16 {
            return 0.0;
        }
        let mut stack = vec![(c, 0u16)];
        let mut total = 0f32;
        while let Some(&(cur, depth)) = stack.last() {
            let length = dist(cur[0], cur[1]) + dist(cur[1], cur[2]) + dist(cur[2], cur[3]);
            let gap = f64::from(length) - f64::from(dist(cur[0], cur[3]));
            stack.pop();
            if gap * gap / scale > 1e-16 && depth < 20 {
                let [s, c1, c2, e] = cur;
                let l1 = mid(s, c1);
                let r2 = mid(c2, e);
                let m = mid(c1, c2);
                let l2 = mid(l1, m);
                let r1 = mid(m, r2);
                let lm = mid(l2, r1);
                stack.push(([lm, r1, r2, e], depth + 1));
                stack.push(([s, l1, l2, lm], depth + 1));
            } else {
                total += length;
            }
        }
        total
    }
    let blend = |a: P, c: P| -> P {
        let k = 1.0f32 / 3.0;
        ((a.0 + 2.0 * c.0) * k, (a.1 + 2.0 * c.1) * k)
    };
    let mut nums = Vec::new();
    let mut cmds = Vec::new();
    let mut token = String::new();
    let flush = |token: &mut String, nums: &mut Vec<f32>| {
        if !token.is_empty() {
            nums.push(blink_number(token));
            token.clear();
        }
    };
    for c in d.chars() {
        match c {
            'M' | 'L' | 'Q' => {
                flush(&mut token, &mut nums);
                cmds.push((c, nums.len()));
            }
            ',' | ' ' => flush(&mut token, &mut nums),
            _ => token.push(c),
        }
    }
    flush(&mut token, &mut nums);
    let mut total = 0f32;
    let mut cur = (0f32, 0f32);
    for (c, at) in cmds {
        let pt = |k: usize| -> P {
            (
                nums.get(at + 2 * k).copied().unwrap_or(0.0),
                nums.get(at + 2 * k + 1).copied().unwrap_or(0.0),
            )
        };
        match c {
            'M' => cur = pt(0),
            'L' => {
                let next = pt(0);
                total += dist(cur, next);
                cur = next;
            }
            _ => {
                let (ctrl, next) = (pt(0), pt(1));
                total += cubic([cur, blend(cur, ctrl), blend(next, ctrl), next]);
                cur = next;
            }
        }
    }
    f64::from(total)
}

/// A `translate(…)` coordinate as Blink reads it back from the attribute.
fn translate_number(v: f64) -> f32 {
    blink_number(&js(v).to_string())
}

/// A path number as Blink's SVG parser reads it: digits accumulated in
/// single precision, the fraction with a running power of 0.1.
fn blink_number(token: &str) -> f32 {
    let (sign, rest) = match token.strip_prefix('-') {
        Some(r) => (-1.0f32, r),
        None => (1.0, token.strip_prefix('+').unwrap_or(token)),
    };
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(i) => (&rest[..i], rest[i + 1..].parse::<i32>().unwrap_or(0)),
        None => (rest, 0),
    };
    let (int_part, frac_part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let mut integer = 0f32;
    let mut multiplier = 1f32;
    for b in int_part.bytes().rev() {
        integer += multiplier * f32::from(b - b'0');
        multiplier *= 10.0;
    }
    let mut decimal = 0f32;
    let mut frac = 1f32;
    for b in frac_part.bytes() {
        frac *= 0.1;
        decimal += f32::from(b - b'0') * frac;
    }
    let mut number = integer + decimal;
    if exponent != 0 {
        number *= 10f64.powi(exponent) as f32;
    }
    number * sign
}

/// A length attribute set to `v` as Blink reads it back: the number is cut
/// to 7 decimals, then rounded to single precision.
fn svg_length(v: f64) -> f64 {
    let text = js(v).to_string();
    let cut = match text.split_once('.') {
        Some((int, frac)) if !frac.contains('e') => {
            format!("{int}.{}", &frac[..frac.len().min(7)])
        }
        _ => text,
    };
    cut.parse::<f32>().map_or(v, f64::from)
}

/// `generateRoundedPath(points, 5)`.
fn rounded_path(pts: &[Point]) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            d.push_str(&format!("M{},{}", js(p.x), js(p.y)));
            continue;
        }
        if i + 1 < pts.len() {
            let (a, b) = (pts[i - 1], pts[i + 1]);
            let (l1, l2) = (dist(a, *p), dist(*p, b));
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
                        js(p.x - nx1 * cut),
                        js(p.y - ny1 * cut),
                        js(p.x),
                        js(p.y),
                        js(p.x + nx2 * cut),
                        js(p.y + ny2 * cut)
                    ));
                    continue;
                }
            }
        }
        d.push_str(&format!("L{},{}", js(p.x), js(p.y)));
    }
    d
}

// ---------------------------------------------------------------------------
// Layout

/// A `LayoutData` node as the class database builds it.
struct ElkNode {
    id: String,
    parent: Option<String>,
    /// Namespaces: their index and measured title.
    group: Option<(usize, f64, f64)>,
    /// Namespaces: their title.
    label: Option<String>,
    shape: &'static str,
    padding: Option<f64>,
    /// Measured size (leaves).
    w: f64,
    h: f64,
    /// Center of the measured box, relative to the node's position: not 0
    /// for hand-drawn outlines, which overflow their nominal box unevenly.
    shift: (f64, f64),
}

/// A namespace frame as `insertCluster`'s `rect` draws it.
struct Frame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    /// The title's translation.
    label_x: f64,
    label_y: f64,
}

/// Where the layout put everything, in diagram space.
struct Placed {
    /// Node centers and sizes: classes, notes, interfaces.
    nodes: Vec<(Point, f64, f64)>,
    /// Namespace frames, in paint order.
    clusters: Vec<(usize, Frame)>,
    /// Link routes, as handed to `insertEdge`.
    lines: Vec<Option<Vec<Point>>>,
    /// Link label centers.
    label_centers: Vec<Option<Point>>,
    /// Cardinality centers: start, end.
    terminals: Vec<[Option<Point>; 2]>,
    /// Bounds of the whole drawing: x0, y0, x1, y1.
    bounds: (f64, f64, f64, f64),
    /// The laid out data, for the line hops (ELK only).
    data: Option<LayoutData>,
    /// dagre: the routes as `insertEdge` draws them, by link.
    dagre: Option<Vec<Option<DagreEdge>>>,
    /// dagre: what goes in the root groups, in paint order.
    root: Option<DagreRoot>,
    /// grid: each link as `insertEdge` draws it, and its label helper node.
    grid: Option<Vec<(Option<crate::grid::GridEdgePaint>, Option<String>)>>,
    /// `layered`: the routed links, by link.
    routed: Option<Vec<Option<RoutedEdge>>>,
    /// The hand-drawn look: the boxes `getBBox` unites, apart from the
    /// rough link paths.
    hd: Option<HdBounds>,
}

/// What a hand-drawn drawing's box is made of, in Chromium's single
/// precision: the class nodes' union, and everything else as plain bounds.
#[derive(Default)]
struct HdBounds {
    nodes: Option<rough::RectF>,
    other: Option<(f64, f64, f64, f64)>,
}

impl HdBounds {
    fn node(&mut self, (x0, y0, x1, y1): (f64, f64, f64, f64)) {
        let r = rough::RectF::from_bounds(x0 as f32, y0 as f32, x1 as f32, y1 as f32);
        self.nodes = Some(self.nodes.map_or(r, |n| n.union(r)));
    }
}

/// `config.elk`, with the schema defaults Mermaid fills in.
fn elk_config(d: &ClassDiagram) -> ElkConfig {
    let get = |k: &str| {
        d.config
            .raw
            .as_ref()
            .and_then(|r| r.path(&format!("elk.{k}")))
    };
    let flag = |k: &str, default: bool| Some(get(k).and_then(Value::as_bool).unwrap_or(default));
    let text = |k: &str| get(k).and_then(Value::as_str).map(str::to_string);
    ElkConfig {
        merge_edges: flag("mergeEdges", false),
        straighten_edges: flag("straightenEdges", true),
        line_hops: Some(match get("lineHops") {
            Some(Value::Bool(b)) => OptValue::Bool(*b),
            Some(Value::Str(s)) => OptValue::Str(s.clone()),
            _ => OptValue::Bool(true),
        }),
        preset: Some(text("preset").unwrap_or_else(|| "default".into())),
        node_placement_strategy: text("nodePlacementStrategy"),
        node_placement_alignment: text("nodePlacementAlignment"),
        cycle_breaking_strategy: text("cycleBreakingStrategy"),
        layering_strategy: text("layeringStrategy"),
        layering_layer_bound: Some(
            get("layeringLayerBound")
                .and_then(Value::as_f64)
                .unwrap_or(4.0),
        ),
        force_node_model_order: flag("forceNodeModelOrder", false),
        consider_model_order: Some(
            text("considerModelOrder").unwrap_or_else(|| "NODES_AND_EDGES".into()),
        ),
        keep_entry_node_on_top: flag("keepEntryNodeOnTop", false),
        orient_feedback_edges: flag("orientFeedbackEdges", true),
    }
}

/// The marker name `getArrowMarker` gives a relation end.
fn arrow_type(kind: Option<RelationKind>) -> String {
    kind.map_or("none", marker).to_string()
}

/// Mermaid's `LayoutData` for the diagram.
fn layout_data(
    d: &ClassDiagram,
    nodes: &[ElkNode],
    node_ids: &[&str],
    links: &[Link],
) -> LayoutData {
    let grid = d.config.layout.as_deref() == Some("grid");
    let nodes = nodes
        .iter()
        .map(|n| elk_mermaid::Node {
            id: n.id.clone(),
            parent_id: n.parent.clone(),
            is_group: n.group.is_some(),
            shape: Some(n.shape.to_string()),
            label: n.label.clone(),
            padding: n.padding,
            label_bbox: n.group.map(|(_, w, h)| Size {
                width: w,
                height: h,
            }),
            outline: if n.group.is_some() {
                Outline::None
            } else {
                Outline::Rect
            },
            // `getBBox` measures in single precision.
            width: n.group.is_none().then_some(f32r(n.w)),
            height: n.group.is_none().then_some(f32r(n.h)),
            ..elk_mermaid::Node::default()
        })
        .collect();
    let edges =
        links
            .iter()
            .map(|l| {
                let rel = l.rel.map(|k| &d.relations[k]);
                let shown = |t: &str| {
                    if t == "none" {
                        String::new()
                    } else {
                        t.to_string()
                    }
                };
                let size = |lb: &Label| Size {
                    width: lb.width,
                    height: lb.height,
                };
                let mut terminals = Vec::new();
                if let Some((t, _)) = &l.start_label {
                    terminals.push((TerminalLabelKey::StartRight, size(t)));
                }
                if let Some((t, _)) = &l.end_label {
                    terminals.push((TerminalLabelKey::EndLeft, size(t)));
                }
                elk_mermaid::Edge {
                    id: l.id.clone(),
                    start: Some(node_ids[l.from].to_string()),
                    end: Some(node_ids[l.to].to_string()),
                    label: Some(rel.and_then(|r| r.title.clone()).unwrap_or_default()),
                    // `insertEdgeLabel` measures an empty label next to the
                    // cardinalities.
                    width: l.label.as_ref().map(|lb| lb.width).or_else(|| {
                        (l.start_label.is_some() || l.end_label.is_some()).then_some(0.0)
                    }),
                    height: l.label.as_ref().map(|lb| lb.height).or_else(|| {
                        (l.start_label.is_some() || l.end_label.is_some()).then_some(0.0)
                    }),
                    arrow_type_start: Some(arrow_type(l.start)),
                    arrow_type_end: Some(arrow_type(l.end)),
                    start_label_right: rel.map(|r| shown(&r.title1)),
                    end_label_left: rel.map(|r| shown(&r.title2)),
                    terminal_label_sizes: (!terminals.is_empty()).then_some(terminals),
                    ..elk_mermaid::Edge::default()
                }
            })
            .collect();
    LayoutData {
        nodes,
        edges,
        direction: Some(if d.direction.is_empty() {
            "TB".to_string()
        } else {
            d.direction.clone()
        }),
        elk: Some(elk_config(d)),
        algorithm: Some(if grid { "grid" } else { "elk.layered" }.into()),
        grid: grid
            .then(|| d.config.raw.as_ref().and_then(|r| r.get("grid")).cloned())
            .flatten(),
        ..LayoutData::default()
    }
}

fn pt(p: P) -> Point {
    Point { x: p.x, y: p.y }
}

/// Grows `b` to take in a box.
/// A hand-drawn node's outline box mapped through its `translate(…)`, as
/// Blink maps a box: each edge offset in single precision.
fn translated_box(c: Point, n: &ElkNode) -> (f64, f64, f64, f64) {
    let (tx, ty) = (translate_number(c.x), translate_number(c.y));
    let (lx, ly) = (
        (n.shift.0 - n.w / 2.0) as f32,
        (n.shift.1 - n.h / 2.0) as f32,
    );
    let (lr, lb) = (lx + n.w as f32, ly + n.h as f32);
    (
        f64::from(tx + lx),
        f64::from(ty + ly),
        f64::from(tx + lr),
        f64::from(ty + lb),
    )
}

/// [`take_in`] for the hand-drawn look's other boxes.
fn hd_other(hd: &mut Option<HdBounds>, x: f64, y: f64, w: f64, h: f64) {
    if let Some(hd) = hd.as_mut() {
        let b = hd.other.get_or_insert((
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ));
        take_in(b, x, y, w, h);
    }
}

fn take_in(b: &mut (f64, f64, f64, f64), x: f64, y: f64, w: f64, h: f64) {
    b.0 = b.0.min(x);
    b.1 = b.1.min(y);
    b.2 = b.2.max(x + w);
    b.3 = b.3.max(y + h);
}

/// Lays the diagram out with Mermaid's ELK glue, or with the `layered`
/// glue (`None` where that fails, and Mermaid falls back to dagre).
fn elk_place(
    d: &ClassDiagram,
    nodes: &[ElkNode],
    node_ids: &[&str],
    links: &[Link],
    ns_labels: &[Label],
    layered: bool,
) -> Option<Placed> {
    let mut data = layout_data(d, nodes, node_ids, links);
    #[cfg(test)]
    let before = data.clone();
    let grid = d.config.layout.as_deref() == Some("grid");
    let mut painted = Vec::new();
    let mut routes = None;
    let ok = if grid {
        // The labels are helper nodes, measured as node labels.
        match crate::grid::lay_out(&mut data, |k| {
            links[k].label.as_ref().map(|l| (l.width, l.height))
        }) {
            Ok(p) => {
                painted = p;
                true
            }
            Err(_) => false,
        }
    } else if layered {
        let raw = d.config.raw.as_ref();
        // `classRenderer-v3-unified.ts`: `state.nodeSpacing || 50`.
        let settings = crate::layered::mermaid::Settings::from_config(
            raw,
            crate::layered::mermaid::or_50(raw, "state.nodeSpacing"),
            crate::layered::mermaid::or_50(raw, "state.rankSpacing"),
        );
        data.elk = Some(crate::layered::mermaid::line_hops_config(raw));
        routes = Some(crate::layered::mermaid::run(&mut data, &settings).ok()?);
        true
    } else {
        elk_mermaid::layout(&mut data).is_ok()
    };
    #[cfg(test)]
    tests::LAST.with(|l| *l.borrow_mut() = Some((before, data.clone())));
    let by_id = |id: &str| data.nodes.iter().find(|n| n.id == id && !n.is_group);
    let mut hd = (d.config.look.as_deref() == Some("handDrawn")).then(HdBounds::default);
    let mut bounds = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let placed_nodes: Vec<(Point, f64, f64)> = nodes
        .iter()
        .filter(|n| n.group.is_none())
        .map(|n| {
            let c = by_id(&n.id)
                .filter(|_| ok)
                .map_or(Point::default(), |o| Point {
                    x: o.x.unwrap_or(0.0),
                    y: o.y.unwrap_or(0.0),
                });
            // The node as `getBBox` measured it.
            let (w, h) = (f32r(n.w), f32r(n.h));
            if n.shift == (0.0, 0.0) {
                take_in(&mut bounds, c.x - w / 2.0, c.y - h / 2.0, w, h);
                hd_other(&mut hd, c.x - w / 2.0, c.y - h / 2.0, w, h);
            } else {
                // The outline's box, offset by the node's translation in
                // single precision.
                let (x0, y0, x1, y1) = translated_box(c, n);
                take_in(&mut bounds, x0, y0, x1 - x0, y1 - y0);
                if let Some(hd) = hd.as_mut() {
                    hd.node((x0, y0, x1, y1));
                }
            }
            (c, n.w, n.h)
        })
        .collect();
    let mut clusters = Vec::new();
    for o in data.nodes.iter().filter(|n| n.is_group && ok) {
        let Some(s) = nodes
            .iter()
            .find(|n| n.id == o.id)
            .and_then(|n| n.group)
            .map(|g| g.0)
        else {
            continue;
        };
        let (bw, bh) = (ns_labels[s].width, ns_labels[s].height);
        let _ = bh;
        let padding = o.padding.unwrap_or(0.0);
        let (nx, ny) = (o.x.unwrap_or(0.0), o.y.unwrap_or(0.0));
        let (nw, nh) = (o.width.unwrap_or(0.0), o.height.unwrap_or(0.0));
        let w = if nw <= bw + padding { bw + padding } else { nw };
        let f = Frame {
            x: nx - w / 2.0,
            y: ny - nh / 2.0,
            w,
            h: nh,
            label_x: nx - bw / 2.0,
            label_y: ny - nh / 2.0,
        };
        take_in(&mut bounds, f.x, f.y, f.w, f.h);
        clusters.push((s, f));
    }
    let mut lines = Vec::with_capacity(links.len());
    let mut label_centers = Vec::with_capacity(links.len());
    let mut terminals = Vec::with_capacity(links.len());
    let mut grid_links = Vec::new();
    let mut routed = routes.as_ref().map(|_| Vec::with_capacity(links.len()));
    for (k, l) in links.iter().enumerate() {
        let i = data.edges.iter().position(|e| e.id == l.id).filter(|_| ok);
        let e = i.map(|i| &data.edges[i]);
        if let (Some(out), Some(routes)) = (routed.as_mut(), routes.as_mut()) {
            let route = i.and_then(|i| routes[i].take());
            out.push(route.zip(e).map(|(route, e)| {
                RoutedEdge::new(
                    route,
                    e.curve.as_deref(),
                    e.arrow_type_start.as_deref(),
                    e.arrow_type_end.as_deref(),
                )
            }));
        }
        let paint = painted.get_mut(k).and_then(Option::take);
        let line: Option<Vec<Point>> = if grid {
            paint
                .as_ref()
                .map(|p| p.points.iter().copied().map(pt).collect())
        } else {
            e.and_then(|e| e.points.as_ref())
                .map(|p| p.iter().copied().map(pt).collect())
        };
        let helper = e.and_then(|e| e.label_node_id.clone());
        let center = match helper.as_deref() {
            Some(h) => data
                .nodes
                .iter()
                .find(|n| n.id == h)
                .and_then(|n| Some(Point { x: n.x?, y: n.y? })),
            None => e.and_then(|e| Some(Point { x: e.x?, y: e.y? })),
        };
        if grid {
            grid_links.push((paint, helper));
        }
        let line = line.filter(|p: &Vec<Point>| p.len() >= 2);
        match routed
            .as_ref()
            .and_then(|r| r.last())
            .and_then(Option::as_ref)
        {
            Some(r) => {
                for p in r.drawn_points() {
                    take_in(&mut bounds, p.x, p.y, 0.0, 0.0);
                }
            }
            None => {
                if let Some(line) = &line {
                    for p in line {
                        take_in(&mut bounds, p.x, p.y, 0.0, 0.0);
                    }
                }
            }
        }
        let label_center = l.label.as_ref().and(center);
        if let (Some(c), Some(lb)) = (label_center, &l.label) {
            take_in(
                &mut bounds,
                c.x - lb.width / 2.0,
                c.y - lb.height / 2.0,
                lb.width,
                lb.height,
            );
            hd_other(
                &mut hd,
                c.x - lb.width / 2.0,
                c.y - lb.height / 2.0,
                lb.width,
                lb.height,
            );
        }
        let mut ends = [None, None];
        for (k, (t, key)) in [
            (&l.start_label, TerminalLabelKey::StartRight),
            (&l.end_label, TerminalLabelKey::EndLeft),
        ]
        .into_iter()
        .enumerate()
        {
            let Some((t, _)) = t else { continue };
            let placed = e
                .and_then(|e| e.terminal_label_centers.as_ref())
                .and_then(|m| elk_mermaid::terminal_get(m, key))
                .map(|p| pt(*p))
                .or_else(|| {
                    let line = line.as_ref()?;
                    if routes.is_some() {
                        // `terminalLabelTranslate` along the route.
                        calc_terminal_label_position(line, k == 0)
                    } else {
                        Some(terminal_position(line, k == 0))
                    }
                })
                .or(center);
            if let Some(p) = placed {
                take_in(
                    &mut bounds,
                    p.x - t.width / 2.0,
                    p.y - t.height / 2.0,
                    t.width,
                    t.height,
                );
                hd_other(
                    &mut hd,
                    p.x - t.width / 2.0,
                    p.y - t.height / 2.0,
                    t.width,
                    t.height,
                );
            }
            ends[k] = placed;
        }
        lines.push(line);
        label_centers.push(label_center);
        terminals.push(ends);
    }
    if !bounds.0.is_finite() {
        bounds = (0.0, 0.0, 0.0, 0.0);
    }
    Some(Placed {
        nodes: placed_nodes,
        clusters,
        lines,
        label_centers,
        terminals,
        bounds,
        data: ok.then_some(data),
        dagre: None,
        root: None,
        grid: grid.then_some(grid_links),
        hd,
        routed,
    })
}

/// The points `insertEdge` draws for a dagre route and the path's `d`:
/// `fixCorners` (unless `rounded`), the marker offsets, then the curve.
fn dagre_path(l: &Link, g: &DagreEdge, curve: &str) -> (Vec<Point>, String) {
    use crate::flowchart::neo::{d3_basis, fix_corners};
    let mut pts = if curve == "rounded" {
        g.points.clone()
    } else {
        fix_corners(&g.points)
    };
    let n = pts.len();
    if n >= 2 {
        let (os, oe) = (marker_offset(l.start), marker_offset(l.end));
        if os > 0.0 {
            pts[0] = toward(pts[0], pts[1], os);
        }
        if oe > 0.0 {
            pts[n - 1] = toward(pts[n - 1], pts[n - 2], oe);
        }
    }
    let d = match curve {
        "linear" => {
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
            d
        }
        "rounded" => rounded_path(&pts),
        _ => d3_basis(&pts),
    };
    (pts, d)
}

/// Lays the diagram out with the dagre port and Mermaid's dagre glue.
/// `None` when the glue cannot (self loops, clusters rendered apart).
fn dagre_place(
    d: &ClassDiagram,
    nodes: &[ElkNode],
    node_ids: &[&str],
    links: &[Link],
    ns_labels: &[Label],
    curve: &str,
) -> Option<Placed> {
    let mut data = layout_data(d, nodes, node_ids, links);
    let num = |key: &str| {
        d.config
            .raw
            .as_ref()
            .and_then(|r| r.path(key))
            .and_then(Value::as_f64)
    };
    // `classRenderer-v3-unified` reads the spacing from the `state` config.
    let spacing = |key: &str| {
        num(key)
            .filter(|&v| v != 0.0)
            .or_else(|| num(&format!("state.{key}")).filter(|&v| v != 0.0))
            .unwrap_or(50.0)
    };
    let title_total = num("flowchart.subGraphTitleMargin.top").unwrap_or(0.0)
        + num("flowchart.subGraphTitleMargin.bottom").unwrap_or(0.0);
    let opts = crate::dagre::mermaid::DagreOptions {
        nodesep: spacing("nodeSpacing"),
        ranksep: spacing("rankSpacing"),
        title_total,
    };
    let mut counter = 0;
    let laid = crate::dagre::mermaid::layout(&mut data, opts, &mut counter).ok()?;
    // The root tree by namespace, link and placed node, and the offset of
    // the root holding each item.
    let groups = nodes.iter().filter(|n| n.group.is_some()).count();
    let zero = Point { x: 0.0, y: 0.0 };
    let mut node_at = vec![zero; nodes.len() - groups];
    let mut cluster_at = vec![zero; d.namespaces.len()];
    let mut edge_at = vec![zero; links.len()];
    struct Shifts<'a> {
        nodes: &'a mut [Point],
        clusters: &'a mut [Point],
        edges: &'a mut [Point],
    }
    fn map_root(
        r: &DagreRoot,
        at: Point,
        nodes: &[ElkNode],
        groups: usize,
        sh: &mut Shifts,
    ) -> DagreRoot {
        let clusters: Vec<usize> = r
            .clusters
            .iter()
            .filter_map(|&i| nodes[i].group.map(|g| g.0))
            .collect();
        for &s in &clusters {
            sh.clusters[s] = at;
        }
        for &k in &r.edges {
            sh.edges[k] = at;
        }
        let items = r
            .items
            .iter()
            .filter_map(|item| match item {
                DagreItem::Node(i) => {
                    let n = i.checked_sub(groups)?;
                    sh.nodes[n] = at;
                    Some(DagreItem::Node(n))
                }
                DagreItem::Root(inner) => {
                    let p = Point {
                        x: at.x + inner.translate.0,
                        y: at.y + inner.translate.1,
                    };
                    Some(DagreItem::Root(Box::new(map_root(
                        inner, p, nodes, groups, sh,
                    ))))
                }
            })
            .collect();
        DagreRoot {
            translate: r.translate,
            clusters,
            edges: r.edges.clone(),
            items,
        }
    }
    let root = map_root(
        &laid.root,
        zero,
        nodes,
        groups,
        &mut Shifts {
            nodes: &mut node_at,
            clusters: &mut cluster_at,
            edges: &mut edge_at,
        },
    );
    let mut bounds = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let by_id = |id: &str| data.nodes.iter().position(|n| n.id == id);
    let mut hd = (d.config.look.as_deref() == Some("handDrawn")).then(HdBounds::default);
    let mut placed_nodes = Vec::new();
    for n in nodes.iter().filter(|n| n.group.is_none()) {
        let o = &data.nodes[by_id(&n.id)?];
        let c = Point {
            x: o.x.unwrap_or(0.0),
            y: o.y.unwrap_or(0.0),
        };
        let (w, h) = (f32r(n.w), f32r(n.h));
        let o = node_at[placed_nodes.len()];
        if n.shift == (0.0, 0.0) {
            take_in(&mut bounds, c.x - w / 2.0 + o.x, c.y - h / 2.0 + o.y, w, h);
            hd_other(&mut hd, c.x - w / 2.0 + o.x, c.y - h / 2.0 + o.y, w, h);
        } else {
            let (x0, y0, x1, y1) = translated_box(c, n);
            take_in(&mut bounds, x0 + o.x, y0 + o.y, x1 - x0, y1 - y0);
            if let Some(hd) = hd.as_mut() {
                hd.node((x0 + o.x, y0 + o.y, x1 + o.x, y1 + o.y));
            }
        }
        placed_nodes.push((c, n.w, n.h));
    }
    let mut clusters = Vec::new();
    let mut painted = Vec::new();
    fn all_clusters(r: &DagreRoot, out: &mut Vec<usize>) {
        out.extend(&r.clusters);
        for item in &r.items {
            if let DagreItem::Root(r) = item {
                all_clusters(r, out);
            }
        }
    }
    all_clusters(&laid.root, &mut painted);
    for &i in &painted {
        let o = &data.nodes[i];
        let Some(s) = nodes
            .iter()
            .find(|n| n.id == o.id)
            .and_then(|n| n.group)
            .map(|g| g.0)
        else {
            continue;
        };
        let bw = ns_labels[s].width;
        let padding = o.padding.unwrap_or(0.0);
        let (nx, ny) = (o.x.unwrap_or(0.0), o.y.unwrap_or(0.0));
        let (nw, nh) = (o.width.unwrap_or(0.0), o.height.unwrap_or(0.0));
        let w = if nw <= bw + padding { bw + padding } else { nw };
        let f = Frame {
            x: nx - w / 2.0,
            y: ny - nh / 2.0,
            w,
            h: nh,
            label_x: nx - bw / 2.0,
            label_y: ny - nh / 2.0 + num("flowchart.subGraphTitleMargin.top").unwrap_or(0.0),
        };
        let o = cluster_at[s];
        take_in(&mut bounds, f.x + o.x, f.y + o.y, f.w, f.h);
        clusters.push((s, f));
    }
    let mut lines = Vec::with_capacity(links.len());
    let mut label_centers = Vec::with_capacity(links.len());
    let mut terminals = Vec::with_capacity(links.len());
    let mut dagre = Vec::with_capacity(links.len());
    for (li, l) in links.iter().enumerate() {
        let o = edge_at[li];
        let k = data.edges.iter().position(|e| e.id == l.id);
        let dg = k.and_then(|k| laid.edges[k].clone());
        let line = dg.as_ref().map(|g| g.data_points.clone());
        if let Some(g) = &dg {
            for p in &g.points {
                take_in(&mut bounds, p.x + o.x, p.y + o.y, 0.0, 0.0);
            }
        }
        let center = dg.as_ref().and_then(|g| g.label).map(|c| Point {
            x: c.x,
            y: c.y + title_total / 2.0,
        });
        // `resolveEdgeLabelPosition`: a route clipped at a cluster, or whose
        // middle point the path misses, moves the label along.
        let center = match (&dg, center) {
            (Some(g), Some(c)) => {
                let (_, dpath) = dagre_path(l, g, curve);
                let mid = g.points.get(g.points.len() / 2).copied();
                let moved = g.changed
                    || mid.is_some_and(|p| {
                        !crate::flowchart::neo::label_coordinate_in_path(p, &dpath)
                    });
                let shift = moved
                    .then(|| {
                        use crate::dagre::mermaid::calc_label_position;
                        let u = calc_label_position(&g.points)?;
                        let o = calc_label_position(&g.original)?;
                        Some((u.x - o.x, u.y - o.y))
                    })
                    .flatten();
                Some(shift.map_or(c, |(dx, dy)| Point {
                    x: c.x + dx,
                    y: c.y + dy,
                }))
            }
            (_, c) => c,
        };
        let label_center = l.label.as_ref().and(center);
        if let (Some(c), Some(lb)) = (label_center, &l.label) {
            take_in(
                &mut bounds,
                c.x - lb.width / 2.0 + o.x,
                c.y - lb.height / 2.0 + o.y,
                lb.width,
                lb.height,
            );
            hd_other(
                &mut hd,
                c.x - lb.width / 2.0 + o.x,
                c.y - lb.height / 2.0 + o.y,
                lb.width,
                lb.height,
            );
        }
        // `positionEdgeLabel`: the cardinalities follow the path as cut at
        // the clusters, else dagre's route.
        let path = dg.as_ref().map(|g| {
            if g.changed {
                g.points.clone()
            } else {
                g.original.clone()
            }
        });
        let mut ends = [None, None];
        for (k, t) in [&l.start_label, &l.end_label].into_iter().enumerate() {
            let Some((t, _)) = t else { continue };
            let Some(path) = path.as_ref().filter(|p| !p.is_empty()) else {
                continue;
            };
            let Some(p) = calc_terminal_label_position(path, k == 0) else {
                continue;
            };
            take_in(
                &mut bounds,
                p.x - t.width / 2.0 + o.x,
                p.y - t.height / 2.0 + o.y,
                t.width,
                t.height,
            );
            hd_other(
                &mut hd,
                p.x - t.width / 2.0 + o.x,
                p.y - t.height / 2.0 + o.y,
                t.width,
                t.height,
            );
            ends[k] = Some(p);
        }
        lines.push(line);
        label_centers.push(label_center);
        terminals.push(ends);
        dagre.push(dg);
    }
    if !bounds.0.is_finite() {
        bounds = (0.0, 0.0, 0.0, 0.0);
    }
    Some(Placed {
        nodes: placed_nodes,
        clusters,
        lines,
        label_centers,
        terminals,
        bounds,
        data: None,
        dagre: Some(dagre),
        root: Some(root),
        grid: None,
        routed: None,
        hd,
    })
}

/// The crate's ELK-style geometry, for the dagre layouts.
fn geometry_place(
    geo: Geometry,
    links: &[Link],
    ns_labels: &[Label],
    gclusters: &[GCluster],
) -> Placed {
    let mut order: Vec<usize> = (0..gclusters.len()).collect();
    order.sort_by_key(|&s| elk::depth(gclusters, s));
    let clusters = order
        .into_iter()
        .filter_map(|s| {
            let r = geo.cluster_rects[s]?;
            Some((
                s,
                Frame {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    label_x: r.x + (r.w - ns_labels[s].width) / 2.0,
                    label_y: r.y,
                },
            ))
        })
        .collect();
    let mut label_centers = Vec::with_capacity(links.len());
    let mut terminals = Vec::with_capacity(links.len());
    for (k, l) in links.iter().enumerate() {
        let Some(line) = geo.polylines[k].as_ref().filter(|p| p.len() >= 2) else {
            label_centers.push(None);
            terminals.push([None, None]);
            continue;
        };
        // Self loops get no label slot from the layout: the label then sits
        // beside the loop, at its middle.
        // ELK's label box is the label rounded up; Mermaid centers the label
        // on the box's top left corner plus its own half size.
        let slot = geo.label_rects[k].map(|r| match &l.label {
            Some(lb) => Point {
                x: r.x + lb.width / 2.0,
                y: r.y + lb.height / 2.0,
            },
            None => r.center(),
        });
        let slot = slot.or_else(|| {
            let lb = l.label.as_ref()?;
            let total: f64 = line.windows(2).map(|w| dist(w[0], w[1])).sum();
            let m = point_along(line, total / 2.0);
            Some(Point {
                x: m.x - lb.width / 2.0,
                y: m.y,
            })
        });
        label_centers.push(slot);
        terminals.push([
            l.start_label
                .as_ref()
                .map(|_| terminal_position(line, true)),
            l.end_label.as_ref().map(|_| terminal_position(line, false)),
        ]);
    }
    Placed {
        nodes: geo
            .node_rects
            .iter()
            .map(|r| (r.center(), r.w, r.h))
            .collect(),
        clusters,
        lines: geo.polylines,
        label_centers,
        terminals,
        bounds: geo.bounds,
        data: None,
        dagre: None,
        root: None,
        grid: None,
        routed: None,
        hd: None,
    }
}

// ---------------------------------------------------------------------------
// Diagram

pub(crate) fn render(d: &ClassDiagram, o: &RenderOptions) -> String {
    let theme = Theme::resolve(&d.config, "class");
    let size = theme
        .s("fontSize")
        .trim()
        .trim_end_matches("px")
        .parse::<f64>()
        .ok()
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(FONT_SIZE);
    let previous = THEME_FONT_SIZE.with(|f| f.replace(size));
    let out = render_themed(d, o, &theme);
    THEME_FONT_SIZE.with(|f| f.set(previous));
    out
}

/// Mermaid's `getNamespaceLayoutIds` (12.4.1): the layout id of each
/// namespace. A namespace whose name is also a class, note or interface id
/// becomes `<name>-namespace` (then `-namespace-1`, ...), so it is never its
/// own child in the layout graph.
fn namespace_layout_ids(d: &ClassDiagram) -> Vec<String> {
    let clashes = |id: &str| {
        d.classes.iter().any(|c| c.id == id)
            || d.notes.iter().any(|n| n.id == id)
            || d.interfaces.iter().any(|i| i.id == id)
    };
    let mut assigned: Vec<String> = Vec::new();
    d.namespaces
        .iter()
        .map(|n| {
            if !clashes(&n.id) {
                return n.id.clone();
            }
            let taken = |id: &str, assigned: &[String]| {
                clashes(id)
                    || d.namespaces.iter().any(|m| m.id == id)
                    || assigned.iter().any(|a| a == id)
            };
            let mut layout_id = format!("{}-namespace", n.id);
            let mut k = 1;
            while taken(&layout_id, &assigned) {
                layout_id = format!("{}-namespace-{k}", n.id);
                k += 1;
            }
            assigned.push(layout_id.clone());
            layout_id
        })
        .collect()
}

fn render_themed(d: &ClassDiagram, o: &RenderOptions, theme: &Theme) -> String {
    let id = esc(&o.id_prefix);
    let look = d.config.look.clone().unwrap_or_else(|| "neo".into());
    let look = look.as_str();
    let ctx = Ctx::new(theme, look, d.config.hand_drawn_seed());
    let elk_layout = !matches!(
        d.config.layout.as_deref(),
        Some("dagre" | "dagre-wrapper" | "dagre-d3")
    );
    // `resolveEdgeCurveType`: class links carry no curve of their own.
    let edge_curve = d
        .config
        .lookup("flowchart", "curve")
        .and_then(Value::as_str)
        .unwrap_or("basis")
        .to_string();
    let dir = Direction::from_keyword(&d.direction).unwrap_or_default();
    let class_cfg = |key: &str| d.config.lookup("class", key);
    let class_padding = d
        .config
        .raw
        .as_ref()
        .and_then(|r| r.path("class.padding"))
        .and_then(Value::as_f64);
    let hide_empty = class_cfg("hideEmptyMembersBox")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let nc = d.classes.len();
    let nn = d.notes.len();
    // With `hierarchicalNamespaces: false`, only declared namespaces are
    // drawn, flat, and their contents move to the nearest declared one.
    let hierarchical = class_cfg("hierarchicalNamespaces")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let ns_pos = |id: &str| d.namespaces.iter().position(|n| n.id == id);
    let ns_index = |ns: &Option<String>| -> Option<usize> {
        let mut cur = ns_pos(ns.as_deref()?)?;
        if hierarchical {
            return Some(cur);
        }
        for _ in 0..d.namespaces.len() {
            let n = &d.namespaces[cur];
            if n.explicit {
                return Some(cur);
            }
            cur = ns_pos(n.parent.as_deref()?)?;
        }
        None
    };
    let drawn = |n: &super::Namespace| hierarchical || n.explicit;
    let layout_ids = namespace_layout_ids(d);
    let class_index = |name: &str| d.classes.iter().position(|c| c.id == name);

    // Nodes: classes, then notes, then interfaces.
    let node_html = d
        .config
        .raw
        .as_ref()
        .and_then(|r| r.get("htmlLabels"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    // Edge labels follow the effective setting, which falls back to the
    // flowchart's.
    let edge_html = d
        .config
        .raw
        .as_ref()
        .and_then(|r| {
            r.get("htmlLabels").and_then(Value::as_bool).or_else(|| {
                r.get("flowchart")
                    .and_then(|f| f.get("htmlLabels"))
                    .and_then(Value::as_bool)
            })
        })
        .unwrap_or(true);
    let boxes: Vec<ClassBox> = d
        .classes
        .iter()
        .map(|c| class_box(c, hide_empty, node_html))
        .collect();
    let note_labels: Vec<Label> = d
        .notes
        .iter()
        .map(|n| text_label(&n.text, FontStyle::Regular))
        .collect();
    // The hand-drawn look sizes a note by its rough outline (`getBBox`).
    let hd_notes: Vec<Option<(f64, f64, f64, f64)>> = note_labels
        .iter()
        .map(|l| {
            let (w, h) = (
                l.width + 2.0 * NOTE_PADDING,
                l.height.max(LINE_HEIGHT) + 2.0 * NOTE_PADDING,
            );
            (look == "handDrawn")
                .then(|| {
                    rough::rectangle(
                        -w / 2.0,
                        -h / 2.0,
                        w,
                        h,
                        &rough_options(true, &ctx.note_border, ctx.seed),
                    )
                    .bbox()
                })
                .flatten()
        })
        .collect();
    let iface_labels: Vec<Label> = d
        .interfaces
        .iter()
        .map(|i| text_label(&i.label, FontStyle::Regular))
        .collect();
    // The hand-drawn look sizes a class by its rough outline (`getBBox`).
    let hd_boxes: Vec<Option<HdBox>> = d
        .classes
        .iter()
        .zip(&boxes)
        .map(|(c, b)| (look == "handDrawn").then(|| hd_box(c, b, &ctx)))
        .collect();
    let mut gnodes: Vec<GNode> = Vec::with_capacity(nc + nn + d.interfaces.len());
    for ((c, b), hd) in d.classes.iter().zip(&boxes).zip(&hd_boxes) {
        let (w, h) = hd.as_ref().map_or((b.w, b.h), |hd| (hd.bbox.2, hd.bbox.3));
        gnodes.push(GNode {
            w,
            h,
            cluster: ns_index(&c.parent),
        });
    }
    for (n, l) in d.notes.iter().zip(&note_labels) {
        gnodes.push(GNode {
            w: l.width + 2.0 * NOTE_PADDING,
            h: l.height.max(LINE_HEIGHT) + 2.0 * NOTE_PADDING,
            cluster: ns_index(&n.parent),
        });
    }
    for l in &iface_labels {
        gnodes.push(GNode {
            w: l.width + 32.0,
            h: LINE_HEIGHT + 24.0,
            cluster: None,
        });
    }
    let node_of = |name: &str| -> Option<usize> {
        if let Some(i) = class_index(name) {
            return Some(i);
        }
        name.strip_prefix("interface")
            .and_then(|k| k.parse::<usize>().ok())
            .filter(|&k| k < d.interfaces.len())
            .map(|k| nc + nn + k)
    };

    // Links: notes first, then relations.
    let mut links: Vec<Link> = Vec::new();
    for (k, n) in d.notes.iter().enumerate() {
        let Some(c) = n.class.as_deref().and_then(class_index) else {
            continue;
        };
        links.push(Link {
            id: format!("edgeNote{k}"),
            from: nc + k,
            to: c,
            start: None,
            end: None,
            pattern: "dotted",
            style: "fill: none;;;fill: none",
            hd_style: ";fill: none",
            label: None,
            start_label: None,
            end_label: None,
            rel: None,
        });
    }
    for (k, r) in d.relations.iter().enumerate() {
        let (Some(from), Some(to)) = (node_of(&r.id1), node_of(&r.id2)) else {
            continue;
        };
        let terminal = |t: &str| {
            (t != "none" && !t.is_empty()).then(|| {
                (
                    if edge_html {
                        label(t, FontStyle::Regular, TERMINAL_FONT_SIZE, TERMINAL_HEIGHT)
                    } else {
                        svg_label(t, TERMINAL_FONT_SIZE, false)
                    },
                    shown_text(t).encode_utf16().count(),
                )
            })
        };
        links.push(Link {
            id: format!("id_{}_{}_{}", r.id1, r.id2, k + 1),
            from,
            to,
            start: r.type1,
            end: r.type2,
            pattern: if r.dotted { "dashed" } else { "solid" },
            style: ";;;",
            hd_style: ";",
            label: r.title.as_deref().filter(|t| !t.is_empty()).map(|t| {
                if edge_html {
                    text_label(t, FontStyle::Regular)
                } else {
                    // The label's box is its 2px background, as `getBBox`
                    // measures it.
                    let mut l = svg_label(t, FONT_SIZE, false);
                    if let Some(st) = &l.svg {
                        let (_, _, w, h) = text_bbox(st);
                        l.width = svg_length(w + 4.0);
                        l.height = svg_length(h + 4.0);
                    }
                    l
                }
            }),
            start_label: terminal(&r.title1),
            end_label: terminal(&r.title2),
            rel: Some(k),
        });
    }
    let gedges: Vec<GEdge> = links
        .iter()
        .map(|l| GEdge {
            from: End::Node(l.from),
            to: End::Node(l.to),
            min_len: 1,
            label: l.label.as_ref().map(|l| (l.width, l.height)),
        })
        .collect();
    let ns_labels: Vec<Label> = d
        .namespaces
        .iter()
        .map(|n| {
            text_label(
                if hierarchical { &n.label } else { &n.id },
                FontStyle::Regular,
            )
        })
        .collect();
    let gclusters: Vec<GCluster> = d
        .namespaces
        .iter()
        .zip(&ns_labels)
        .map(|(n, l)| GCluster {
            parent: if hierarchical {
                ns_index(&n.parent)
            } else {
                None
            },
            title: (l.width, l.height),
        })
        .collect();
    let extent = |_: usize, w: f64, h: f64, vertical: bool, _: f64, _: bool| {
        if vertical {
            h / 2.0
        } else {
            w / 2.0
        }
    };
    let placed = {
        // Mermaid's `getData()`: namespaces, classes, notes, interfaces;
        // note links, then relations.
        let mut nodes: Vec<ElkNode> = Vec::new();
        for (s, (n, l)) in d.namespaces.iter().zip(&ns_labels).enumerate() {
            if !drawn(n) {
                continue;
            }
            nodes.push(ElkNode {
                id: layout_ids[s].clone(),
                parent: if hierarchical {
                    n.parent
                        .as_deref()
                        .and_then(ns_pos)
                        .map(|k| layout_ids[k].clone())
                } else {
                    None
                },
                group: Some((s, l.width, l.height)),
                label: Some(if hierarchical { &n.label } else { &n.id }.clone()),
                shape: "rect",
                padding: Some(class_padding.unwrap_or(16.0)),
                w: 0.0,
                h: 0.0,
                shift: (0.0, 0.0),
            });
        }
        let ns_id = |k: Option<usize>| k.map(|k| layout_ids[k].clone());
        for (k, (c, g)) in d.classes.iter().zip(&gnodes).enumerate() {
            nodes.push(ElkNode {
                id: c.id.clone(),
                parent: ns_id(ns_index(&c.parent)),
                group: None,
                label: None,
                shape: "classBox",
                padding: None,
                w: g.w,
                h: g.h,
                shift: hd_boxes[k].as_ref().map_or((0.0, 0.0), |hd| {
                    (hd.bbox.0 + hd.bbox.2 / 2.0, hd.bbox.1 + hd.bbox.3 / 2.0)
                }),
            });
        }
        for ((n, g), hd) in d.notes.iter().zip(&gnodes[nc..]).zip(&hd_notes) {
            nodes.push(ElkNode {
                id: n.id.clone(),
                parent: ns_id(ns_index(&n.parent)),
                group: None,
                label: None,
                shape: "note",
                padding: Some(class_padding.unwrap_or(6.0)),
                w: hd.map_or(g.w, |b| b.2),
                h: hd.map_or(g.h, |b| b.3),
                shift: hd.map_or((0.0, 0.0), |b| (b.0 + b.2 / 2.0, b.1 + b.3 / 2.0)),
            });
        }
        for (i, g) in d.interfaces.iter().zip(&gnodes[nc + nn..]) {
            nodes.push(ElkNode {
                id: i.id.clone(),
                parent: None,
                group: None,
                label: None,
                shape: "rect",
                padding: None,
                w: g.w,
                h: g.h,
                shift: (0.0, 0.0),
            });
        }
        let node_ids: Vec<&str> = d
            .classes
            .iter()
            .map(|c| c.id.as_str())
            .chain(d.notes.iter().map(|n| n.id.as_str()))
            .chain(d.interfaces.iter().map(|i| i.id.as_str()))
            .collect();
        if elk_layout {
            let layered = d.config.layout.as_deref() == Some("layered");
            elk_place(d, &nodes, &node_ids, &links, &ns_labels, layered)
                .or_else(|| dagre_place(d, &nodes, &node_ids, &links, &ns_labels, &edge_curve))
        } else {
            dagre_place(d, &nodes, &node_ids, &links, &ns_labels, &edge_curve)
        }
    };
    let placed = match placed {
        Some(p) => p,
        None => {
            let geo = elk::geometry_port_aligned(&Graph {
                dir,
                nodes: &gnodes,
                edges: &gedges,
                clusters: &gclusters,
                spacing: Spacing {
                    node: 40.0,
                    rank: 40.0,
                    edge: 20.0,
                    cluster_padding: 24.0,
                    title_gap: 3.0,
                    margin: 12.0,
                },
                extent: &extent,
            });
            geometry_place(geo, &links, &ns_labels, &gclusters)
        }
    };

    // Bounds, with the title.
    let (mut x0, mut y0, mut x1, mut y1) = placed.bounds;
    let title = d.title.as_deref().filter(|t| !t.trim().is_empty());
    let title_x = (x0 + x1) / 2.0;
    if let Some(t) = title {
        let tw = arial_width(t, FONT_SIZE, FontStyle::Regular);
        x0 = x0.min(title_x - tw / 2.0);
        x1 = x1.max(title_x + tw / 2.0);
        y0 = y0.min(-25.0 - 0.905 * FONT_SIZE);
    }
    if elk_layout || placed.dagre.is_some() {
        // `getBBox`, in single precision.
        let (a, b, c, e) = (f32r(x0), f32r(y0), f32r(x1), f32r(y1));
        (x0, y0, x1, y1) = (a, b, a + f32r(c - a), b + f32r(e - b));
    }
    let header = |x0: f64, y0: f64, x1: f64, y1: f64| {
        let (vx, vy) = (x0 - VIEW_PADDING, y0 - VIEW_PADDING);
        let (vw, vh) = (x1 - x0 + 2.0 * VIEW_PADDING, y1 - y0 + 2.0 * VIEW_PADDING);
        format!(
            r#"<svg id="{id}" width="100%" xmlns="http://www.w3.org/2000/svg" class="classDiagram" style="max-width: {}px;" viewBox="{} {} {} {}" role="graphics-document document" aria-roledescription="classDiagram""#,
            js(vw),
            js(vx),
            js(vy),
            js(vw),
            js(vh)
        )
    };

    let mut out = String::with_capacity(16 * 1024);
    let acc_title = d.acc_title.as_deref().filter(|t| !t.is_empty());
    let acc_descr = d.acc_descr.as_deref().filter(|t| !t.is_empty());
    out.push_str(&header(x0, y0, x1, y1));
    let header_len = out.len();
    if acc_descr.is_some() {
        let _ = write!(out, r#" aria-describedby="chart-desc-{id}""#);
    }
    if acc_title.is_some() {
        let _ = write!(out, r#" aria-labelledby="chart-title-{id}""#);
    }
    out.push('>');
    if let Some(t) = acc_title {
        let _ = write!(out, r#"<title id="chart-title-{id}">{}</title>"#, esc(t));
    }
    if let Some(t) = acc_descr {
        let _ = write!(out, r#"<desc id="chart-desc-{id}">{}</desc>"#, esc(t));
    }
    out.push_str("<style>");
    let svg_id = crate::css::id_selector(&id);
    let style_options = StyleOptions {
        theme,
        look,
        svg_id: &svg_id,
    };
    let user = format!("{}{}", user_styles(&d.config), class_css(d, edge_html));
    let css = stylesheet(
        &style_options,
        &diagram_css(theme, &style_options, look),
        &user,
    );
    escape_text(&css, &mut out);
    out.push_str("</style><g>");
    out.push_str(&MARKERS.replace("id=\"ID_", &format!("id=\"{id}_")));

    // Namespaces, outer ones first.
    // Each part's SVG; emitted flat or as dagre's root tree.
    let mut cluster_svg = vec![String::new(); d.namespaces.len()];
    // The hand-drawn look: the union of the rough frames' boxes.
    let mut hd_clusters: Option<rough::RectF> = None;
    for (s, r) in &placed.clusters {
        let s = *s;
        let out = &mut cluster_svg[s];
        if !drawn(&d.namespaces[s]) {
            continue;
        }
        let l = &ns_labels[s];
        let _ = write!(
            out,
            r#"<g class="cluster undefined" id="{id}-{}" data-look="{}">{}<g class="cluster-label" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5;"><span class="nodeLabel"><p>{}</p></span></div></foreignObject></g></g>"#,
            esc(&layout_ids[s]),
            esc(look),
            if look == "handDrawn" {
                // `rc.path(createRoundedRectPathD(…))` with roughness 0.7: a
                // hachure fill in the background color, then the outline.
                let mut o = rough::Options::mermaid_node(1.3, ctx.seed);
                o.fill_weight = 3.0;
                let shape = rough::path(&square_rect_path(r.x, r.y, r.w, r.h), &o);
                if let Some(b) = shape.bbox() {
                    let b = rough::RectF::from_f64(b);
                    hd_clusters = Some(hd_clusters.map_or(b, |c| c.union(b)));
                }
                let mut g = String::from("<g>");
                for set in &shape.sets {
                    let (stroke, width) = match set.kind {
                        rough::SetKind::FillSketch => (theme.s("clusterBkg"), "3"),
                        _ => (theme.s("clusterBorder"), "1.3"),
                    };
                    let _ = write!(
                        g,
                        r#"<path d="{}" stroke="{}" stroke-width="{width}" fill="none" stroke-dasharray="0 0" style=""></path>"#,
                        set.to_path(),
                        esc(&stroke),
                    );
                }
                g.push_str("</g>");
                g
            } else {
                format!(
                    r#"<rect style="" x="{}" y="{}" width="{}" height="{}"></rect>"#,
                    js(r.x),
                    js(r.y),
                    js(r.w),
                    js(r.h)
                )
            },
            js(r.label_x),
            js(r.label_y),
            js(l.width),
            js(l.height),
            l.html
        );
    }

    // Link paths.
    // (link, d, style, the attributes after the style).
    let mut paths: Vec<(usize, String, String, String)> = Vec::new();
    // dagre paints the links in its graph's order.
    let link_order: Vec<usize> = match &placed.root {
        // `layout_data` lists the links in order.
        Some(root) => root.paint_order(),
        None => (0..links.len()).collect(),
    };
    for (k, l) in link_order.iter().map(|&k| (k, &links[k])) {
        let Some(line) = placed.lines[k].as_ref().filter(|p| p.len() >= 2) else {
            continue;
        };
        let dg = placed.dagre.as_ref().and_then(|g| g[k].as_ref());
        let routed = placed.routed.as_ref().and_then(|r| r[k].as_ref());
        let (d_path, len) = match dg {
            _ if routed.is_some() => {
                let d_path = routed.map(|r| r.path.d.clone()).unwrap_or_default();
                let len = f64::from(crate::flowchart::path_length::total_length(&d_path));
                (d_path, len)
            }
            Some(g) => {
                let (_, d_path) = dagre_path(l, g, &edge_curve);
                let len = f64::from(crate::flowchart::path_length::chromium_length(&d_path));
                (d_path, len)
            }
            None if placed.grid.is_some() => {
                let d_path = placed
                    .grid
                    .as_ref()
                    .and_then(|g| g[k].0.as_ref())
                    .map(|p| p.d.clone())
                    .unwrap_or_default();
                let len = path_length(&d_path);
                (d_path, len)
            }
            None => {
                let mut pts = line.clone();
                let n = pts.len();
                let (os, oe) = (marker_offset(l.start), marker_offset(l.end));
                if os > 0.0 {
                    pts[0] = toward(pts[0], pts[1], os);
                }
                if oe > 0.0 {
                    pts[n - 1] = toward(pts[n - 1], pts[n - 2], oe);
                }
                let d_path = rounded_path(&pts);
                let len = path_length(&d_path);
                (d_path, len)
            }
        };
        let dash = dash_array(len, l.pattern != "solid");
        let points = base64(
            match routed {
                Some(r) => crate::layered::route_path::points_json(&r.route),
                None => points_json(line),
            }
            .as_bytes(),
        );
        let style = if ctx.look == "handDrawn" {
            l.hd_style.to_string()
        } else if ctx.look == "neo" {
            format!("stroke-dasharray: {dash}; stroke-dashoffset: 0;{}", l.style)
        } else {
            l.style.to_string()
        };
        let mut rest = String::new();
        let _ = write!(
            rest,
            r#" data-edge="true" data-et="edge" data-id="{}" data-points="{points}" data-look="{}""#,
            esc(&l.id),
            esc(&ctx.look),
        );
        let margin = if ctx.look == "neo" { "-margin" } else { "" };
        if let Some(m) = l.start {
            let _ = write!(
                rest,
                r#" marker-start="url(#{id}_classDiagram-{}Start{margin})""#,
                marker(m)
            );
        }
        if let Some(m) = l.end {
            let _ = write!(
                rest,
                r#" marker-end="url(#{id}_classDiagram-{}End{margin})""#,
                marker(m)
            );
        }
        paths.push((k, d_path, style, rest));
    }
    // `applyElkLineJumps`: hops where links cross.
    if let Some(data) = &placed.data {
        let rendered: Vec<RenderedEdgePath> = paths
            .iter()
            .map(|(k, d_path, style, _)| RenderedEdgePath {
                id: links[*k].id.clone(),
                data_points: placed.lines[*k]
                    .as_ref()
                    .map(|line| line.iter().map(|p| P::new(p.x, p.y)).collect()),
                d: d_path.clone(),
                style: style.clone(),
            })
            .collect();
        let hops = if placed.grid.is_some() {
            line_hops::apply_grid_line_jumps(data, &rendered)
        } else {
            line_hops::apply_elk_line_jumps(data, &rendered)
        };
        for rw in hops {
            let path = &mut paths[rw.path];
            if let Some((s, e)) = rw.dasharray {
                path.2 = rewrite_dasharray_style(&path.2, path_length(&rw.d), s, e);
            }
            path.1 = rw.d;
        }
    }
    // The hand-drawn look: `rc.path(linePath, { roughness: 0.3 })`, whose
    // outline `getBBox` adds to the drawing's box.
    if ctx.look == "handDrawn" {
        let mut o = rough::Options::default();
        o.roughness = 0.3;
        o.seed = ctx.seed;
        let mut edges: Option<rough::RectF> = None;
        for path in &mut paths {
            let shape = rough::path(&path.1, &o);
            if let Some(b) = shape.bbox() {
                let r = rough::RectF::from_f64(b);
                edges = Some(edges.map_or(r, |e| e.union(r)));
            }
            path.1 = shape.sets.first().map(|s| s.to_path()).unwrap_or_default();
        }
        // `getBBox` of the root group: its groups' boxes (clusters, link
        // paths, labels, nodes) united one by one.
        let hd = placed.hd.as_ref().filter(|_| title.is_none());
        let root = match hd {
            Some(hd) => {
                let other = hd.other.map(|(a, b, c, e)| {
                    rough::RectF::from_bounds(a as f32, b as f32, c as f32, e as f32)
                });
                [hd_clusters, edges, other, hd.nodes]
                    .into_iter()
                    .flatten()
                    .reduce(rough::RectF::union)
            }
            None => edges.map(|e| {
                let (bx, by, bw, bh) = e.to_f64();
                let (x0, y0) = (x0.min(bx), y0.min(by));
                let (x1, y1) = (f32r(x1).max(f32r(bx + bw)), f32r(y1).max(f32r(by + bh)));
                rough::RectF::from_f64((x0, y0, f32r(x1 - x0), f32r(y1 - y0)))
            }),
        };
        if let Some(r) = root {
            let (x, y, w, h) = r.to_f64();
            out.replace_range(..header_len, &header(x, y, x + w, y + h));
        }
    }
    let mut path_svg = vec![String::new(); links.len()];
    let path_order: Vec<usize> = paths.iter().map(|p| p.0).collect();
    for (k, d_path, style, rest) in &paths {
        let l = &links[*k];
        let out = &mut path_svg[*k];
        if ctx.look == "handDrawn" {
            // rough.js draws the path: its own stroke attributes first.
            let _ = write!(
                out,
                r##"<path d="{d_path}" stroke="#000" stroke-width="1" fill="none" id="{id}-{}" class="edge-thickness-normal edge-pattern-{} transition relation" style="{style}""##,
                esc(&l.id),
                l.pattern,
            );
        } else {
            let _ = write!(
                out,
                r#"<path d="{d_path}" id="{id}-{}" class="edge-thickness-normal edge-pattern-{} relation" style="{style}""#,
                esc(&l.id),
                l.pattern,
            );
        }
        out.push_str(rest);
        out.push_str("></path>");
    }

    // Link labels and cardinalities: per link, its label, then its
    // cardinalities.
    let mut parts: Vec<Vec<String>> = vec![Vec::new(); links.len()];
    let mut label_order: Vec<usize> = Vec::new();
    let mut helper_svg = String::new();
    for (k, l) in link_order.iter().map(|&k| (k, &links[k])) {
        let mut frags: Vec<String> = Vec::new();
        if placed.lines[k].as_ref().filter(|p| p.len() >= 2).is_none() {
            continue;
        }
        // grid: the label is a helper node, painted with the nodes.
        let helper = placed.grid.as_ref().and_then(|g| g[k].1.as_deref());
        if let (Some(helper), Some(lb), Some(c)) = (helper, &l.label, placed.label_centers[k]) {
            let _ = write!(
                helper_svg,
                r#"<g class="label edgeLabel" id="{}" transform="translate({}, {})"><rect width="0.1" height="0.1"></rect><g class="label" style="display: inline-block" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}"><div style="{}" xmlns="http://www.w3.org/1999/xhtml"><span style="display: inline-block" class="nodeLabel"><p>{}</p></span></div></foreignObject></g></g>"#,
                esc(helper),
                js(c.x),
                js(c.y),
                js(-lb.width / 2.0),
                js(-lb.height / 2.0),
                js(lb.width),
                js(lb.height),
                if lb.width >= NOTE_WRAP {
                    "display: table; white-space: break-spaces; line-height: 1.5; max-width: 120px; text-align: center; width: 120px;"
                } else {
                    "display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 120px; text-align: center;"
                },
                lb.html
            );
            if l.start_label.is_none() && l.end_label.is_none() {
                continue;
            }
        }
        if elk_layout && l.label.is_none() && l.start_label.is_none() && l.end_label.is_none() {
            continue;
        }
        let slot = placed.label_centers[k].filter(|_| helper.is_none());
        match (&l.label, slot) {
            (Some(lb), Some(c)) if lb.svg.is_some() => {
                let t = lb.svg.as_ref().expect("svg label");
                let (x, y, w, h) = text_bbox(t);
                frags.push(format!(
                    r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{}" transform="translate({}, {})"><g><rect class="background" style="" x="{}" y="{}" width="{}" height="{}"></rect><text y="-10.1" text-anchor="middle" style="">{}</text></g></g></g>"#,
                    js(c.x),
                    js(c.y),
                    esc(&l.id),
                    js(-(x + w / 2.0)),
                    js(-(y + h / 2.0)),
                    js(x - 2.0),
                    js(y - 2.0),
                    js(w + 4.0),
                    js(h + 4.0),
                    svg_text::tspans(t, true, "normal", None, None)
                ));
            }
            (Some(lb), Some(c)) => {
                let mut frag = String::new();
                let _ = write!(
                    frag,
                    r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{}" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" class="labelBkg" style="display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 200px; text-align: center;"><span class="edgeLabel"><p>{}</p></span></div></foreignObject></g></g>"#,
                    js(c.x),
                    js(c.y),
                    esc(&l.id),
                    js(-lb.width / 2.0),
                    js(-lb.height / 2.0),
                    js(lb.width),
                    js(lb.height),
                    lb.html
                );
                frags.push(frag);
            }
            _ if !edge_html => {
                // `createText` hands back the bare text of an empty label and
                // leaves its background group behind, next to it.
                frags.push(format!(
                    r#"<g class="edgeLabel"><g class="label" data-id="{}" transform="translate(0, 0)"><text y="-10.1" text-anchor="middle"><tspan class="text-outer-tspan row" x="0" y="-0.1em" dy="1.1em" text-anchor="middle"></tspan></text></g></g><g><rect class="background" style="stroke: none"></rect></g>"#,
                    esc(&l.id)
                ));
            }
            _ => {
                let mut frag = String::new();
                let _ = write!(
                    frag,
                    r#"<g class="edgeLabel"><g class="label" data-id="{}" transform="translate(0, 0)"><foreignObject width="0" height="0"><div xmlns="http://www.w3.org/1999/xhtml" class="labelBkg" style="display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 200px; text-align: center;"><span class="edgeLabel"></span></div></foreignObject></g></g>"#,
                    esc(&l.id)
                );
                frags.push(frag);
            }
        }
        for (t, end) in [(&l.start_label, 0), (&l.end_label, 1)] {
            let Some((t, chars)) = t else { continue };
            let Some(p) = placed.terminals[k][end] else {
                continue;
            };
            if let Some(st) = &t.svg {
                let (x, y, w, h) = text_bbox(st);
                frags.push(format!(
                    r#"<g class="edgeTerminals" transform="translate({}, {})"><g class="inner" transform="translate({}, {})"><g><rect class="background" style="stroke: none"></rect><text y="-10.1" text-anchor="middle">{}</text></g></g></g>"#,
                    js(p.x),
                    js(p.y),
                    js(-(x + w / 2.0)),
                    js(-(y + h / 2.0)),
                    svg_text::tspans(st, true, "normal", None, None)
                ));
                continue;
            }
            let mut frag = String::new();
            let _ = write!(
                frag,
                r#"<g class="edgeTerminals" transform="translate({}, {})"><g class="inner" transform="translate({}, {})"><foreignObject width="{}" height="{}" style="width: {}px; height: {}px;"><div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5;"><span class="edgeLabel"><p>{}</p></span></div></foreignObject></g></g>"#,
                js(p.x),
                js(p.y),
                js(-t.width / 2.0),
                js(-t.height / 2.0),
                js(t.width),
                js(t.height),
                js((*chars as f64 * 9.0).max(t.width)),
                js(t.height),
                t.html
            );
            frags.push(frag);
        }
        parts[k] = frags;
        label_order.push(k);
    }

    // Nodes: classes, notes, interfaces.
    let mut node_svg = vec![String::new(); placed.nodes.len()];
    for (i, (c, b)) in d.classes.iter().zip(&boxes).enumerate() {
        let out = &mut node_svg[i];
        let slots = palette(theme, "borderColorArray").len();
        let color = color_theme(theme).then(|| i % slots);
        write_class(
            out,
            &id,
            c,
            b,
            hd_boxes[i].as_ref(),
            color,
            &ctx,
            placed.nodes[i].0,
        );
    }
    let note_style = format!(
        "fill:{} !important;stroke:{} !important",
        ctx.note_bkg, ctx.note_border
    );
    let note_label_style = "text-align:left !important;white-space:nowrap !important";
    let hand_drawn = look == "handDrawn";
    for (k, (n, l)) in d.notes.iter().zip(&note_labels).enumerate() {
        let c = placed.nodes[nc + k].0;
        let (rw, rh) = (gnodes[nc + k].w, gnodes[nc + k].h);
        let out = &mut node_svg[nc + k];
        let _ = write!(
            out,
            r#"<g class="{} undefined" id="{id}-{}" data-look="{}" transform="translate({}, {})"><g class="basic label-container outer-path">"#,
            if hand_drawn { "rough-node" } else { "node" },
            esc(&n.id),
            esc(look),
            js(c.x),
            js(c.y)
        );
        let paint = Paint {
            fill: ctx.note_bkg.clone(),
            stroke: ctx.note_border.clone(),
            width: "1.3".into(),
            dash: "0 0".into(),
            style: note_style.clone(),
            bare: true,
        };
        rough_rect(
            out,
            -rw / 2.0,
            -rh / 2.0,
            rw,
            rh,
            &paint,
            ctx.look == "handDrawn",
            ctx.seed,
        );
        let _ = write!(
            out,
            r#"</g><g class="label noteLabel" style="{note_label_style}" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}"><div style="text-align: center; {}" xmlns="http://www.w3.org/1999/xhtml"><span style="{note_label_style}" class="nodeLabel markdown-node-label"><p>{}</p></span></div></foreignObject></g></g>"#,
            js(-l.width / 2.0),
            js(-l.height / 2.0),
            js(l.width),
            js(l.height),
            if l.width > NOTE_WRAP {
                "white-space: break-spaces; display: table; line-height: 1.5; max-width: 120px; width: 120px;"
            } else {
                "white-space: nowrap; display: table-cell; line-height: 1.5; max-width: 120px;"
            },
            l.html
        );
    }
    for (k, (i, l)) in d.interfaces.iter().zip(&iface_labels).enumerate() {
        let (c, rw, rh) = placed.nodes[nc + nn + k];
        let out = &mut node_svg[nc + nn + k];
        let _ = write!(
            out,
            r#"<g class="node undefined" id="{id}-{}" data-look="neo" transform="translate({}, {})"><rect class="basic label-container" style="opacity:0; !important" x="{}" y="{}" width="{}" height="{}"></rect><g class="label" style="" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 120px; text-align: center;"><span class="nodeLabel"><p>{}</p></span></div></foreignObject></g></g>"#,
            esc(&i.id),
            js(c.x),
            js(c.y),
            js(-rw / 2.0),
            js(-rh / 2.0),
            js(rw),
            js(rh),
            js(-l.width / 2.0),
            js(-LINE_HEIGHT / 2.0),
            js(l.width),
            js(l.height),
            l.html
        );
    }
    let frags = Frags {
        clusters: &cluster_svg,
        paths: &path_svg,
        labels: &parts,
        nodes: &node_svg,
    };
    out.push_str(r#"<g class="root">"#);
    match &placed.root {
        Some(root) => frags.emit_root(&mut out, root),
        None => {
            out.push_str(r#"<g class="clusters">"#);
            for (s, _) in &placed.clusters {
                out.push_str(&cluster_svg[*s]);
            }
            out.push_str(if elk_layout {
                r#"</g><g class="edges edgePaths">"#
            } else {
                r#"</g><g class="edgePaths">"#
            });
            for &k in &path_order {
                out.push_str(&path_svg[k]);
            }
            out.push_str(r#"</g><g class="edgeLabels">"#);
            if elk_layout {
                for &k in &label_order {
                    for frag in &parts[k] {
                        out.push_str(frag);
                    }
                }
            } else {
                Frags::interleave(&mut out, &parts, &label_order);
            }
            out.push_str(r#"</g><g class="nodes">"#);
            for n in &node_svg {
                out.push_str(n);
            }
            out.push_str(&helper_svg);
            out.push_str("</g>");
        }
    }
    out.push_str("</g></g>");
    // `insertLookDefs`.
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
            r#"<text text-anchor="middle" x="{}" y="-25" class="classDiagramTitleText">{}</text>"#,
            js(title_x),
            esc(t)
        );
    }
    out.push_str("</svg>");
    out
}

/// The SVG of each namespace, link path, link label and node.
struct Frags<'a> {
    clusters: &'a [String],
    paths: &'a [String],
    labels: &'a [Vec<String>],
    nodes: &'a [String],
}

impl Frags<'_> {
    /// dagre inserts the labels of all links concurrently: each link adds
    /// one element per await, so they interleave round by round.
    fn interleave(out: &mut String, labels: &[Vec<String>], order: &[usize]) {
        let rounds = order.iter().map(|&k| labels[k].len()).max().unwrap_or(0);
        for r in 0..rounds {
            for &k in order {
                if let Some(frag) = labels[k].get(r) {
                    out.push_str(frag);
                }
            }
        }
    }

    /// The groups of one dagre `<g class="root">`, nested roots included.
    fn emit_root(&self, out: &mut String, root: &DagreRoot) {
        out.push_str(r#"<g class="clusters">"#);
        for &s in &root.clusters {
            out.push_str(&self.clusters[s]);
        }
        out.push_str(r#"</g><g class="edgePaths">"#);
        for &k in &root.edges {
            out.push_str(&self.paths[k]);
        }
        out.push_str(r#"</g><g class="edgeLabels">"#);
        Self::interleave(out, self.labels, &root.edges);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        /// The `LayoutData` of the last ELK layout: before and after.
        pub(super) static LAST: RefCell<Option<(LayoutData, LayoutData)>> = const { RefCell::new(None) };
    }

    fn num(v: Option<f64>) -> String {
        v.map_or("null".into(), |v| {
            format!("{:?}", v).replace("inf", "1e999")
        })
    }

    fn s(v: &Option<String>) -> String {
        v.as_ref().map_or("null".into(), |v| format!("{:?}", v))
    }

    fn data_json(d: &LayoutData) -> String {
        let nodes: Vec<String> = d
            .nodes
            .iter()
            .map(|n| {
                format!(
                    r#"{{"id":{:?},"parentId":{},"isGroup":{},"shape":{},"label":{},"padding":{},"labelBBox":{},"width":{},"height":{},"x":{},"y":{}}}"#,
                    n.id,
                    s(&n.parent_id),
                    n.is_group,
                    s(&n.shape),
                    s(&n.label),
                    num(n.padding),
                    n.label_bbox.map_or("null".into(), |b| format!(
                        r#"{{"width":{:?},"height":{:?}}}"#,
                        b.width, b.height
                    )),
                    num(n.width),
                    num(n.height),
                    num(n.x),
                    num(n.y)
                )
            })
            .collect();
        let edges: Vec<String> = d
            .edges
            .iter()
            .map(|e| {
                let pts = e.points.as_ref().map_or("null".into(), |p| {
                    format!(
                        "[{}]",
                        p.iter()
                            .map(|p| format!(r#"{{"x":{:?},"y":{:?}}}"#, p.x, p.y))
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                });
                let tls = e.terminal_label_sizes.as_ref().map_or("null".into(), |m| {
                    format!(
                        "{{{}}}",
                        m.iter()
                            .map(|(k, v)| format!(
                                r#""{}":{{"width":{:?},"height":{:?}}}"#,
                                k.name(),
                                v.width,
                                v.height
                            ))
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                });
                let tlc = e.terminal_label_centers.as_ref().map_or("null".into(), |m| {
                    format!(
                        "{{{}}}",
                        m.iter()
                            .map(|(k, v)| format!(r#""{}":{{"x":{:?},"y":{:?}}}"#, k.name(), v.x, v.y))
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                });
                format!(
                    r#"{{"id":{:?},"start":{},"end":{},"label":{},"width":{},"height":{},"arrowTypeStart":{},"arrowTypeEnd":{},"startLabelRight":{},"endLabelLeft":{},"terminalLabelSizes":{},"points":{},"curve":{},"x":{},"y":{},"terminalLabelCenters":{}}}"#,
                    e.id,
                    s(&e.start),
                    s(&e.end),
                    s(&e.label),
                    num(e.width),
                    num(e.height),
                    s(&e.arrow_type_start),
                    s(&e.arrow_type_end),
                    s(&e.start_label_right),
                    s(&e.end_label_left),
                    tls,
                    pts,
                    s(&e.curve),
                    num(e.x),
                    num(e.y),
                    tlc
                )
            })
            .collect();
        format!(
            r#"{{"direction":{},"nodes":[{}],"edges":[{}]}}"#,
            s(&d.direction),
            nodes.join(","),
            edges.join(",")
        )
    }

    /// `CLASS_ELK_DUMP=dir cargo test --lib class_elk_dump` writes the
    /// `LayoutData` of each class fixture case, before and after the ELK
    /// layout, to `dir/class-<n>.json`.
    #[cfg(feature = "mermaid12")]
    #[test]
    fn class_elk_dump() {
        let Ok(dir) = std::env::var("CLASS_ELK_DUMP") else {
            return;
        };
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/svg/class.txt"
        ))
        .unwrap();
        let options = RenderOptions {
            id_prefix: "d".into(),
            ..RenderOptions::mermaid12()
        };
        for (n, pair) in text.lines().collect::<Vec<_>>().chunks(2).enumerate() {
            let src = pair[0].strip_prefix(">>> ").unwrap();
            let mut out = String::new();
            let mut it = src.chars();
            while let Some(c) = it.next() {
                if c == '\\' {
                    match it.next() {
                        Some('n') => out.push('\n'),
                        Some('t') => out.push('\t'),
                        Some(o) => out.push(o),
                        None => out.push('\\'),
                    }
                } else {
                    out.push(c);
                }
            }
            LAST.with(|l| *l.borrow_mut() = None);
            let _ = crate::render_with(&out, &options);
            if let Some((before, after)) = LAST.with(|l| l.borrow_mut().take()) {
                std::fs::write(
                    format!("{dir}/class-{n}.json"),
                    format!(
                        r#"{{"before":{},"after":{}}}"#,
                        data_json(&before),
                        data_json(&after)
                    ),
                )
                .unwrap();
            }
        }
    }
}
