//! Mermaid 12.3's `blockRenderer`: the block layout, the shared
//! `rendering-util` node shapes and labels (`insertNode`, `labelHelper`,
//! `createText`), edges (`insertEdge`, `insertEdgeLabel`) and markers, with
//! Chromium's `getBBox` (single precision) for every measurement Mermaid
//! reads back from the DOM.

use crate::browser_math::{BrowserMath, BrowserMath64};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use super::{Block, Edge, Node};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::rough;
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::text::{arial_width, layout_units, FontStyle};
use crate::theme::{Theme, V};
use crate::RenderOptions;

// ---------------------------------------------------------------------------
// Bounding boxes (Chromium computes them in single precision)

/// A box as Skia maps and unites boxes: left, top, right, bottom.
#[derive(Clone, Copy, Debug, Default)]
struct BBox {
    l: f32,
    t: f32,
    r: f32,
    b: f32,
    valid: bool,
}

impl BBox {
    fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        let (l, t) = (x as f32, y as f32);
        BBox {
            l,
            t,
            r: l + w as f32,
            b: t + h as f32,
            valid: true,
        }
    }

    fn from_points(points: impl IntoIterator<Item = (f64, f64)>) -> Self {
        let (mut l, mut t, mut r, mut b) = (
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        );
        let mut any = false;
        for (x, y) in points {
            let (x, y) = (x as f32, y as f32);
            l = l.min(x);
            t = t.min(y);
            r = r.max(x);
            b = b.max(y);
            any = true;
        }
        if !any {
            return BBox::default();
        }
        BBox {
            l,
            t,
            r,
            b,
            valid: true,
        }
    }

    fn w(self) -> f32 {
        self.r - self.l
    }

    fn h(self) -> f32 {
        self.b - self.t
    }

    fn translate(self, tx: f64, ty: f64) -> Self {
        let (tx, ty) = (tx as f32, ty as f32);
        BBox {
            l: self.l + tx,
            t: self.t + ty,
            r: self.r + tx,
            b: self.b + ty,
            ..self
        }
    }

    fn union(self, o: BBox) -> BBox {
        if !o.valid {
            return self;
        }
        if !self.valid {
            return o;
        }
        BBox {
            l: self.l.min(o.l),
            t: self.t.min(o.t),
            r: self.r.max(o.r),
            b: self.b.max(o.b),
            valid: true,
        }
    }

    /// A shape with an empty fill box does not count in its container's box.
    fn shape(self) -> Self {
        BBox {
            valid: self.valid && self.w() > 0.0 && self.h() > 0.0,
            ..self
        }
    }
}

// ---------------------------------------------------------------------------
// Number formatting

/// A CSS length as Chromium serializes it: six significant digits.
fn css_num(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return js_num(v);
    }
    let digits = v.abs().log10().floor() as i32 + 1;
    let decimals = (6 - digits).max(0) as usize;
    let mut s = format!("{v:.decimals$}");
    if s.contains('.') {
        s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// d3-path's rounding to three decimals (`Math.round(x * 1e3) / 1e3`).
fn round3(v: f64) -> f64 {
    let k = v * 1000.0;
    let f = k.floor();
    let r = if k - f >= 0.5 { f + 1.0 } else { f };
    r / 1000.0
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// `JSON.stringify` of a number.
fn json_num(v: f64) -> String {
    if v.is_finite() {
        js_num(v)
    } else {
        "null".into()
    }
}

// ---------------------------------------------------------------------------
// Styles

const STYLES: &str = r#"${genColor(options)}
  .label {
    font-family: ${options.fontFamily};
    color: ${options.nodeTextColor || options.textColor};
  }
  .cluster-label text {
    fill: ${options.titleColor};
  }
  .cluster-label span {
    color: ${options.titleColor};
  }



  .label text,span {
    fill: ${options.nodeTextColor || options.textColor};
    color: ${options.nodeTextColor || options.textColor};
  }

  .node rect,
  .node circle,
  .node ellipse,
  .node polygon,
  .node path {
    fill: ${options.mainBkg};
    stroke: ${options.nodeBorder};
    /* From the theme, as every other diagram does. Pinned at 1px here, so block drew a
       thinner border than an identical flowchart node under any theme asking for more --
       the neo theme asks for 2. Nothing downstream corrected it: the neo rules set stroke
       and filter, never stroke-width. */
    stroke-width: ${options.strokeWidth ?? 1}px;
  }
  .flowchart-label text {
    text-anchor: middle;
  }
  // .flowchart-label .text-outer-tspan {
  //   text-anchor: middle;
  // }
  // .flowchart-label .text-inner-tspan {
  //   text-anchor: start;
  // }

  .node .label {
    text-align: center;
  }
  .node.clickable {
    cursor: pointer;
  }

  .arrowheadPath {
    fill: ${options.arrowheadColor};
  }

  .edgePaths .path {
    stroke: ${options.lineColor};
    stroke-width: 2.0px;
  }

  .flowchart-link {
    stroke: ${options.lineColor};
    fill: none;
  }

  .edgeLabel {
    background-color: ${options.edgeLabelBackground};
    /*
     * This is for backward compatibility with existing code that didn't
     * add a `<p>` around edge labels.
     *
     * TODO: We should probably remove this in a future release.
     */
    p {
      margin: 0;
      padding: 0;
      display: inline;
    }
    rect {
      opacity: 0.5;
      background-color: ${options.edgeLabelBackground};
      fill: ${options.edgeLabelBackground};
    }
    text-align: center;
  }

  /* For html labels only */
  .labelBkg {
    background-color: ${options.edgeLabelBackground};
  }

  .node .cluster {
    // fill: ${fade(options.mainBkg, 0.5)};
    fill: ${fade(options.clusterBkg, 0.5)};
    stroke: ${fade(options.clusterBorder, 0.2)};
    box-shadow: rgba(50, 50, 93, 0.25) 0px 13px 27px -5px, rgba(0, 0, 0, 0.3) 0px 8px 16px -8px;
    stroke-width: 1px;
  }

  .cluster text {
    fill: ${options.titleColor};
  }

  .cluster span {
    color: ${options.titleColor};
  }
  /* .cluster div {
    color: ${options.titleColor};
  } */

  div.mermaidTooltip {
    position: absolute;
    text-align: center;
    max-width: 200px;
    padding: 2px;
    font-family: ${options.fontFamily};
    font-size: 12px;
    background: ${options.tertiaryColor};
    border: 1px solid ${options.border2};
    border-radius: 2px;
    pointer-events: none;
    z-index: 100;
  }

  .flowchartTitleText {
    text-anchor: middle;
    font-size: 18px;
    fill: ${options.textColor};
  }
  ${getIconStyles()}
"#;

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

/// The redux colour themes' palette (`borderColorArray`), if this theme
/// paints per-container colours.
fn palette(theme: &Theme) -> Option<Vec<String>> {
    if !matches!(theme.name.as_str(), "redux-color" | "redux-dark-color") {
        return None;
    }
    match theme.get("borderColorArray") {
        V::Arr(a) if !a.is_empty() => Some(a.iter().map(V::to_js_string).collect()),
        _ => None,
    }
}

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

/// `genColor`: per-composite palette rules.
fn gen_color(theme: &Theme, look: &str) -> String {
    let Some(borders) = palette(theme) else {
        return String::new();
    };
    let bkg: Vec<String> = match theme.get("bkgColorArray") {
        V::Arr(a) => a.iter().map(V::to_js_string).collect(),
        _ => Vec::new(),
    };
    let look = safe_look(look);
    let mut out = String::new();
    for i in 0..borders.len() {
        let fill = if bkg.is_empty() {
            String::new()
        } else {
            format!("fill: {};", bkg[i % bkg.len()])
        };
        let _ = write!(
            out,
            "\n\n    [data-look=\"{look}\"][data-color-id=\"color-{i}\"].node rect.composite {{\n      stroke: {};\n      {fill}\n    }}\n",
            borders[i % borders.len()]
        );
    }
    out
}

fn fade(color: &str, opacity: f64) -> String {
    use crate::color;
    color::rgba(
        color::channel(color, 'r'),
        color::channel(color, 'g'),
        color::channel(color, 'b'),
        opacity,
    )
}

/// A declaration list as the CSS object model serializes it.
fn cssom(decls: &[(String, String, bool)]) -> String {
    let mut out = String::new();
    for (k, v, important) in decls {
        if !out.is_empty() {
            out.push(' ');
        }
        let v = crate::dom::normalize_color(v).unwrap_or_else(|| v.clone());
        let _ = write!(
            out,
            "{k}: {v}{};",
            if *important { " !important" } else { "" }
        );
    }
    out
}

/// Parses `a:b !important;c:d` into declarations.
fn parse_decls(s: &str) -> Vec<(String, String, bool)> {
    let mut out: Vec<(String, String, bool)> = Vec::new();
    for part in s.split(';') {
        let Some((k, v)) = part.split_once(':') else {
            continue;
        };
        let k = k.trim().to_ascii_lowercase();
        let mut v = v.trim().to_string();
        let mut important = false;
        if let Some(stripped) = v.strip_suffix("!important") {
            v = stripped.trim().to_string();
            important = true;
        }
        if k.is_empty()
            || v.is_empty()
            || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            || crate::svg::safe_css_value(&v).is_none()
        {
            continue;
        }
        match out.iter_mut().find(|d| d.0 == k) {
            Some(d) => *d = (k, v, important),
            None => out.push((k, v, important)),
        }
    }
    out
}

/// `createCssStyles`' class definition rules, as CSSOM text.
fn class_rules(diagram: &Block) -> String {
    let mut out = String::new();
    for c in &diagram.classes {
        if !c
            .id
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '_')
        {
            continue;
        }
        let mut rule = |element: &str, styles: &[String]| {
            let decls = parse_decls(&styles.join(";"))
                .into_iter()
                .map(|(k, v, _)| (k, v, true))
                .collect::<Vec<_>>();
            let body = cssom(&decls);
            if body.is_empty() {
                let _ = write!(out, "\n.{} {element} {{ }}", c.id);
            } else {
                let _ = write!(out, "\n.{} {element} {{ {body} }}", c.id);
            }
        };
        if !c.styles.is_empty() {
            rule("> *", &c.styles);
            rule("span", &c.styles);
        }
        if !c.text_styles.is_empty() {
            let ts: Vec<String> = c
                .text_styles
                .iter()
                .map(|s| s.replacen("color", "fill", 1))
                .collect();
            rule("tspan", &ts);
        }
    }
    out
}

const MARKERS: &str = r#"<marker id="{ID}_block-pointEnd" class="marker block" viewBox="0 0 10 10" refX="5" refY="5" markerUnits="userSpaceOnUse" markerWidth="8" markerHeight="8" orient="auto"><path d="M 0 0 L 10 5 L 0 10 z" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"></path></marker><marker id="{ID}_block-pointStart" class="marker block" viewBox="0 0 10 10" refX="4.5" refY="5" markerUnits="userSpaceOnUse" markerWidth="8" markerHeight="8" orient="auto"><path d="M 0 5 L 10 10 L 10 0 z" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"></path></marker><marker id="{ID}_block-pointEnd-margin" class="marker block" viewBox="0 0 11.5 14" refX="11.5" refY="7" markerUnits="userSpaceOnUse" markerWidth="10.5" markerHeight="14" orient="auto"><path d="M 0 0 L 11.5 7 L 0 14 z" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"></path></marker><marker id="{ID}_block-pointStart-margin" class="marker block" viewBox="0 0 11.5 14" refX="1" refY="7" markerUnits="userSpaceOnUse" markerWidth="11.5" markerHeight="14" orient="auto"><polygon points="0,7 11.5,14 11.5,0" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"></polygon></marker><marker id="{ID}_block-circleEnd" class="marker block" viewBox="0 0 10 10" refX="11" refY="5" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><circle cx="5" cy="5" r="5" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"></circle></marker><marker id="{ID}_block-circleStart" class="marker block" viewBox="0 0 10 10" refX="-1" refY="5" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><circle cx="5" cy="5" r="5" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"></circle></marker><marker id="{ID}_block-circleEnd-margin" class="marker block" viewBox="0 0 10 10" refY="5" refX="12.25" markerUnits="userSpaceOnUse" markerWidth="14" markerHeight="14" orient="auto"><circle cx="5" cy="5" r="5" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"></circle></marker><marker id="{ID}_block-circleStart-margin" class="marker block" viewBox="0 0 10 10" refX="-2" refY="5" markerUnits="userSpaceOnUse" markerWidth="14" markerHeight="14" orient="auto"><circle cx="5" cy="5" r="5" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"></circle></marker><marker id="{ID}_block-crossEnd" class="marker cross block" viewBox="0 0 11 11" refX="12" refY="5.2" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><path d="M 1,1 l 9,9 M 10,1 l -9,9" class="arrowMarkerPath" style="stroke-width: 2; stroke-dasharray: 1, 0;"></path></marker><marker id="{ID}_block-crossStart" class="marker cross block" viewBox="0 0 11 11" refX="-1" refY="5.2" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><path d="M 1,1 l 9,9 M 10,1 l -9,9" class="arrowMarkerPath" style="stroke-width: 2; stroke-dasharray: 1, 0;"></path></marker><marker id="{ID}_block-crossEnd-margin" class="marker cross block" viewBox="0 0 15 15" refX="17.7" refY="7.5" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="12" orient="auto"><path d="M 1,1 L 14,14 M 1,14 L 14,1" class="arrowMarkerPath" style="stroke-width: 2.5;"></path></marker><marker id="{ID}_block-crossStart-margin" class="marker cross block" viewBox="0 0 15 15" refX="-3.5" refY="7.5" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="12" orient="auto"><path d="M 1,1 L 14,14 M 1,14 L 14,1" class="arrowMarkerPath" style="stroke-width: 2.5; stroke-dasharray: 1, 0;"></path></marker>"#;

// ---------------------------------------------------------------------------
// Context

struct Ctx<'a> {
    theme: &'a Theme,
    look: String,
    font_size: f64,
    padding: f64,
    svg_id: String,
    classes: HashMap<&'a str, &'a [String]>,
    /// `handDrawnSeed`.
    seed: i32,
}

impl Ctx<'_> {
    fn neo(&self) -> bool {
        self.look == "neo"
    }

    fn hand_drawn(&self) -> bool {
        self.look == "handDrawn"
    }
}

/// `getNodeFromBlock`'s node.
struct Spec {
    dom_id: String,
    shape: &'static str,
    label: String,
    rx: f64,
    class: String,
    css_compiled: Vec<String>,
    css_styles: Vec<String>,
    style: String,
    label_style: String,
    width: Option<f64>,
    height: Option<f64>,
    wrapping: f64,
    positioned: bool,
    padding: f64,
    width_in_columns: f64,
    directions: Vec<String>,
}

/// The intersection geometry a shape registers (`node.intersect`).
#[derive(Clone)]
enum Isect {
    Rect,
    Polygon(Vec<(f64, f64)>),
    Circle(f64),
}

/// A drawn node: its group, `getBBox()` of the group, and the node's
/// `width`/`height` once the shape ran `updateNodeBounds`.
struct Drawn {
    g: NodeId,
    bbox: BBox,
    width: f64,
    height: f64,
    isect: Isect,
}

#[derive(Clone, Copy, Default, Debug)]
struct Size {
    w: f64,
    h: f64,
    x: f64,
    y: f64,
}

fn parse_font_size(v: &V) -> Option<f64> {
    match v {
        V::Num(n) => Some(*n),
        V::Str(s) => {
            let t = s.trim_start();
            let end = t
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(t.len());
            t[..end].parse().ok()
        }
        _ => None,
    }
}

/// `getStylesFromArray`.
fn styles_from_array(arr: &[String]) -> (String, String) {
    let mut style = String::new();
    let mut label = String::new();
    for e in arr {
        if e.starts_with("color:") || e.starts_with("text-align:") {
            label.push_str(e);
            label.push(';');
        } else {
            style.push_str(e);
            style.push(';');
        }
    }
    (style, label)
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

/// `compileStyles`: the style map (insertion ordered, later values win).
fn compile_styles(spec: &Spec) -> Vec<(String, String)> {
    let mut list: Vec<String> = spec.css_compiled.clone();
    list.extend(spec.css_styles.iter().cloned());
    list.extend(
        spec.label_style
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    );
    let mut map: Vec<(String, String)> = Vec::new();
    for s in list {
        let mut parts = s.split(':');
        let key = parts.next().unwrap_or("").trim().to_string();
        let value = parts
            .next()
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        match map.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => map.push((key, value)),
        }
    }
    map
}

/// `styles2String`: (labelStyles, nodeStyles).
fn styles2string(spec: &Spec) -> (String, String) {
    let mut label = Vec::new();
    let mut node = Vec::new();
    for (k, v) in compile_styles(spec) {
        let s = format!("{k}:{v} !important");
        if is_label_style(&k) {
            label.push(s);
        } else {
            node.push(s);
        }
    }
    (label.join(";"), node.join(";"))
}

/// Decodes the HTML character references the browser resolves when Mermaid
/// sets a label with `innerHTML`.
fn decode_html(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find(';').filter(|&e| e > 0 && e < 32);
        let decoded = end.and_then(|e| {
            let name = &after[..e];
            let c = if let Some(num) = name.strip_prefix('#') {
                let v = match num.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16).ok(),
                    None => num.parse::<u32>().ok(),
                };
                v.and_then(char::from_u32)
            } else {
                crate::source::named_entity(name)
            };
            c.map(|c| (c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &after[e + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// Labels

/// `createText` + `addHtmlSpan` for an HTML label, inside `label_g`: the
/// `<foreignObject>` and its `div`. Returns the label's measured size.
fn html_label(
    ctx: &Ctx,
    dom: &mut Dom,
    label_g: NodeId,
    text: &str,
    style: &str,
    width: f64,
    is_node: bool,
) -> (f64, f64) {
    let shown = decode_html(&crate::source::decode_entity_markers(text));
    let lines: Vec<&str> = if shown.is_empty() {
        Vec::new()
    } else {
        shown.split('\n').collect()
    };
    let fs = ctx.font_size;
    let natural = layout_units(
        lines
            .iter()
            .map(|l| arial_width(l.trim_matches(' '), fs, FontStyle::Regular))
            .fold(0.0, f64::max),
    );
    let blank = shown
        .trim_matches(|c: char| c.is_ascii_whitespace())
        .is_empty();
    let (mut w, mut h) = if blank {
        (0.0, 0.0)
    } else {
        (natural, lines.len() as f64 * fs * 1.5)
    };
    // `max-width` clamps the div; Mermaid then switches it to a wrapping
    // table when it measures exactly the maximum.
    let mut clamped = false;
    if width.is_finite() && !blank && natural > width {
        w = (width * 64.0).floor() / 64.0;
        let space = arial_width(" ", fs, FontStyle::Regular);
        let mut rows = 0usize;
        for line in &lines {
            let mut used: Option<f64> = None;
            rows += 1;
            for word in line.split(' ').filter(|p| !p.is_empty()) {
                let ww = arial_width(word, fs, FontStyle::Regular);
                used = Some(match used {
                    None => ww,
                    Some(u) if u + space + ww <= w + 1e-9 => u + space + ww,
                    Some(_) => {
                        rows += 1;
                        ww
                    }
                });
            }
        }
        h = rows as f64 * fs * 1.5;
    }
    if width.is_finite() && w == width && !blank {
        clamped = true;
    }
    let fo = dom.append(label_g, "foreignObject");
    dom.num(fo, "width", w).num(fo, "height", h);
    let div = dom.append(fo, "div");
    let label_style = style.replacen("fill:", "color:", 1);
    let mut div_style = String::new();
    if !label_style.is_empty() {
        div_style.push_str(&cssom(&parse_decls(&label_style)));
        div_style.push(' ');
        dom.attr(div, "style", "");
    }
    if clamped {
        div_style.push_str("display: table; white-space: break-spaces; line-height: 1.5;");
    } else {
        div_style.push_str("display: table-cell; white-space: nowrap; line-height: 1.5;");
    }
    if width.is_finite() {
        let _ = write!(
            div_style,
            " max-width: {}px; text-align: center;",
            css_num(width)
        );
    }
    if clamped {
        let _ = write!(div_style, " width: {}px;", css_num(width));
    }
    dom.attr(div, "xmlns", "http://www.w3.org/1999/xhtml");
    if !is_node {
        dom.attr(div, "class", "labelBkg");
    }
    dom.attr(div, "style", div_style);
    let span = dom.append(div, "span");
    if !label_style.is_empty() {
        dom.attr(span, "style", label_style);
    }
    dom.attr(
        span,
        "class",
        if is_node { "nodeLabel" } else { "edgeLabel" },
    );
    if !text.is_empty() {
        let p = dom.append(span, "p");
        let parts: Vec<&str> = shown.split('\n').collect();
        if parts.len() == 1 {
            dom.text(p, shown.clone());
        } else {
            for (i, part) in parts.iter().enumerate() {
                if i > 0 {
                    dom.append(p, "br");
                }
                let t = dom.append_raw(p, String::new());
                let mut esc = String::new();
                crate::dom::escape_text(part, &mut esc);
                dom.text(t, esc);
            }
        }
    }
    (w, h)
}

/// `labelHelper`: the node group, its label group and the label.
fn label_helper(
    ctx: &Ctx,
    dom: &mut Dom,
    parent: NodeId,
    spec: &Spec,
    classes: &str,
    label_style: &str,
) -> (NodeId, NodeId, f64, f64) {
    let g = dom.append(parent, "g");
    dom.attr(
        g,
        "class",
        classes.split_whitespace().collect::<Vec<_>>().join(" "),
    );
    dom.attr(g, "id", spec.dom_id.clone());
    let label_g = dom.append(g, "g");
    dom.attr(label_g, "class", "label");
    dom.attr(label_g, "style", label_style.to_string());
    let width = match spec.width {
        Some(w) if w != 0.0 => w,
        _ => spec.wrapping,
    };
    let (w, h) = html_label(ctx, dom, label_g, &spec.label, label_style, width, true);
    dom.attr(
        label_g,
        "transform",
        format!("translate({}, {})", js_num(-w / 2.0), js_num(-h / 2.0)),
    );
    dom.prepend(label_g, "rect");
    (g, label_g, w, h)
}

/// The box of a label group at its translation.
fn label_bbox(w: f64, h: f64, tx: f64, ty: f64) -> BBox {
    BBox::new(0.0, 0.0, w, h).shape().translate(tx, ty)
}

fn points_attr(points: &[(f64, f64)]) -> String {
    points
        .iter()
        .map(|(x, y)| format!("{},{}", js_num(*x), js_num(*y)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `insertPolygonShape`.
fn polygon(dom: &mut Dom, g: NodeId, w: f64, h: f64, points: &[(f64, f64)]) -> NodeId {
    let p = dom.prepend(g, "polygon");
    dom.attr(p, "points", points_attr(points));
    dom.attr(p, "class", "label-container");
    dom.attr(
        p,
        "transform",
        format!("translate({},{})", js_num(-w / 2.0), js_num(h / 2.0)),
    );
    p
}

/// `rc.path(...)` with no roughness: a group with the fill and the stroke
/// paths.
fn rough_polygon(
    ctx: &mut Ctx,
    dom: &mut Dom,
    g: NodeId,
    spec: &Spec,
    points: &[(f64, f64)],
    node_styles: &str,
) -> NodeId {
    let map = compile_styles(spec);
    let get = |k: &str| {
        map.iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty())
    };
    let fill = get("fill").unwrap_or_else(|| ctx.theme.s("mainBkg"));
    let stroke = get("stroke").unwrap_or_else(|| ctx.theme.s("nodeBorder"));
    let stroke_width = get("stroke-width")
        .map(|w| w.replacen("px", "", 1))
        .filter(|w| !w.is_empty())
        .unwrap_or_else(|| "1.3".into());
    let dash = match get("stroke-dasharray") {
        None => "0 0".to_string(),
        Some(d) => {
            let nums: Vec<f64> = d
                .split_whitespace()
                .map(|t| t.parse::<f64>().unwrap_or(f64::NAN))
                .collect();
            let fix = |v: f64| if v.is_nan() { 0.0 } else { v };
            let (a, b) = if nums.len() == 1 {
                (fix(nums[0]), fix(nums[0]))
            } else {
                (fix(nums[0]), fix(*nums.get(1).unwrap_or(&0.0)))
            };
            format!("{} {}", js_num(a), js_num(b))
        }
    };
    let (fill_d, stroke_d) = rough::classic_polygon_path(points, ctx.seed);
    let rg = dom.prepend(g, "g");
    let style = if !node_styles.is_empty() {
        Some(node_styles.to_string())
    } else if !ctx.hand_drawn() {
        Some(spec.css_styles.join(","))
    } else {
        None
    };
    let fp = dom.append(rg, "path");
    dom.attr(fp, "d", fill_d)
        .attr(fp, "stroke", "none")
        .attr(fp, "stroke-width", "0")
        .attr(fp, "fill", fill);
    let sp = dom.append(rg, "path");
    dom.attr(sp, "d", stroke_d)
        .attr(sp, "stroke", stroke)
        .attr(sp, "stroke-width", stroke_width)
        .attr(sp, "fill", "none")
        .attr(sp, "stroke-dasharray", dash);
    if let Some(s) = style {
        dom.attr(fp, "style", s.clone());
        dom.attr(sp, "style", s);
    }
    dom.attr(rg, "class", "basic label-container outer-path");
    rg
}

/// The shape handler for `spec.shape` (`insertNode`).
fn draw_node(ctx: &mut Ctx, dom: &mut Dom, parent: NodeId, spec: &mut Spec) -> Drawn {
    let classes = format!("node {} ", spec.class);
    let nodep = spec.padding;
    match spec.shape {
        "squareRect" | "roundedRect" => {
            let (label_styles, node_styles) = styles2string(spec);
            spec.label_style = label_styles.clone();
            let (lpx, lpy, rx) = if spec.shape == "squareRect" {
                let lpx = if ctx.neo() { 16.0 } else { nodep * 2.0 };
                let lpy = if ctx.neo() { 12.0 } else { nodep };
                (lpx, lpy, spec.rx)
            } else {
                let radius = match ctx.theme.get("radius") {
                    V::Num(n) => n,
                    V::Undef | V::Null => 5.0,
                    v => v.to_num(),
                };
                (nodep, nodep, radius)
            };
            let (g, label_g, bw, bh) =
                label_helper(ctx, dom, parent, spec, &classes, &label_styles);
            let tw = (bw + lpx * 2.0).max(spec.width.unwrap_or(0.0));
            let th = (bh + lpy * 2.0).max(spec.height.unwrap_or(0.0));
            let (x, y) = (-tw / 2.0, -th / 2.0);
            let r = dom.prepend(g, "rect");
            dom.attr(r, "class", "basic label-container")
                .attr(r, "style", node_styles)
                .num(r, "rx", rx)
                .num(r, "ry", rx)
                .num(r, "x", x)
                .num(r, "y", y)
                .num(r, "width", tw)
                .num(r, "height", th);
            let bbox =
                BBox::new(x, y, tw, th)
                    .shape()
                    .union(label_bbox(bw, bh, -bw / 2.0, -bh / 2.0));
            let _ = label_g;
            Drawn {
                g,
                bbox,
                width: tw,
                height: th,
                isect: Isect::Rect,
            }
        }
        "question" => {
            let (label_styles, node_styles) = styles2string(spec);
            spec.label_style = label_styles.clone();
            let (g, _, bw, bh) = label_helper(ctx, dom, parent, spec, &classes, &label_styles);
            let w = bw + nodep;
            let h = bh + nodep;
            let s = w + h;
            let points = vec![
                (s / 2.0, 0.0),
                (s, -s / 2.0),
                (s / 2.0, -s),
                (0.0, -s / 2.0),
            ];
            let p = polygon(dom, g, s, s, &points);
            dom.attr(
                p,
                "transform",
                format!("translate({}, {})", js_num(-s / 2.0 + 0.5), js_num(s / 2.0)),
            );
            if !node_styles.is_empty() {
                dom.attr(p, "style", node_styles);
            }
            let pb = BBox::from_points(points.iter().copied()).translate(-s / 2.0 + 0.5, s / 2.0);
            let bbox = pb.union(label_bbox(bw, bh, -bw / 2.0, -bh / 2.0));
            Drawn {
                g,
                bbox,
                width: f64::from(pb.w()),
                height: f64::from(pb.h()),
                isect: Isect::Polygon(points),
            }
        }
        "hexagon" => {
            let (label_styles, node_styles) = styles2string(spec);
            spec.label_style = label_styles.clone();
            let f = if ctx.neo() { 3.5 } else { 4.0 };
            let lpx = if ctx.neo() { 70.0 } else { nodep };
            let lpy = if ctx.neo() { 32.0 } else { nodep };
            if spec.width.is_some_and(|w| w != 0.0) || spec.height.is_some_and(|h| h != 0.0) {
                let oh = spec.height.unwrap_or(0.0);
                let m = oh / f;
                spec.width = Some(spec.width.unwrap_or(0.0) - 2.0 * m - lpy);
                spec.height = Some(spec.height.unwrap_or(0.0) - lpx);
            }
            let (g, _, bw, bh) = label_helper(ctx, dom, parent, spec, &classes, &label_styles);
            let h = match spec.height {
                Some(v) if v != 0.0 => v,
                _ => bh,
            } + lpx;
            let m = h / f;
            let w = match spec.width {
                Some(v) if v != 0.0 => v,
                _ => bw,
            } + 2.0 * m
                + lpy;
            let points = vec![
                (m, 0.0),
                (w - m, 0.0),
                (w, -h / 2.0),
                (w - m, -h),
                (m, -h),
                (0.0, -h / 2.0),
            ];
            let p = polygon(dom, g, w, h, &points);
            if !node_styles.is_empty() {
                dom.attr(p, "style", node_styles);
            }
            let pb = BBox::from_points(points.iter().copied()).translate(-w / 2.0, h / 2.0);
            let bbox = pb.union(label_bbox(bw, bh, -bw / 2.0, -bh / 2.0));
            Drawn {
                g,
                bbox,
                width: f64::from(pb.w()),
                height: f64::from(pb.h()),
                isect: Isect::Polygon(points),
            }
        }
        "lean_right" | "lean_left" | "trapezoid" | "inv_trapezoid" => {
            let (label_styles, node_styles) = styles2string(spec);
            spec.label_style = label_styles.clone();
            let lpy = nodep;
            let lpx = if ctx.neo() { nodep * 2.0 } else { nodep };
            let (g, _, bw, bh) = label_helper(ctx, dom, parent, spec, &classes, &label_styles);
            let k = if spec.shape == "inv_trapezoid" {
                2.0
            } else {
                1.0
            };
            let h = (bh + lpy * k).max(spec.height.unwrap_or(0.0));
            let w = (bw + lpx * k).max(spec.width.unwrap_or(0.0) - h);
            let points = match spec.shape {
                "lean_right" => vec![
                    (-3.0 * h / 6.0, 0.0),
                    (w, 0.0),
                    (w + 3.0 * h / 6.0, -h),
                    (0.0, -h),
                ],
                "lean_left" => vec![
                    (0.0, 0.0),
                    (w + 3.0 * h / 6.0, 0.0),
                    (w, -h),
                    (-(3.0 * h) / 6.0, -h),
                ],
                "trapezoid" => vec![
                    (-3.0 * h / 6.0, 0.0),
                    (w + 3.0 * h / 6.0, 0.0),
                    (w, -h),
                    (0.0, -h),
                ],
                _ => vec![
                    (0.0, 0.0),
                    (w, 0.0),
                    (w + 3.0 * h / 6.0, -h),
                    (-3.0 * h / 6.0, -h),
                ],
            };
            let p = polygon(dom, g, w, h, &points);
            if !node_styles.is_empty() {
                dom.attr(p, "style", node_styles);
            }
            let pb = BBox::from_points(points.iter().copied()).translate(-w / 2.0, h / 2.0);
            let bbox = pb.union(label_bbox(bw, bh, -bw / 2.0, -bh / 2.0));
            Drawn {
                g,
                bbox,
                width: f64::from(pb.w()),
                height: f64::from(pb.h()),
                isect: Isect::Polygon(points),
            }
        }
        "subroutine" => {
            let (label_styles, node_styles) = styles2string(spec);
            spec.label_style = label_styles.clone();
            let lpx = if ctx.neo() { 28.0 } else { nodep };
            let lpy = if ctx.neo() { 12.0 } else { nodep };
            let (g, _, bw, bh) = label_helper(ctx, dom, parent, spec, &classes, &label_styles);
            let tw = (bw + 16.0 + lpx).max(spec.width.unwrap_or(0.0));
            let th = (bh + lpy).max(spec.height.unwrap_or(0.0));
            let w = tw - 16.0;
            let h = th;
            let points = vec![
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
            let p = polygon(dom, g, w, h, &points);
            if !node_styles.is_empty() {
                dom.attr(p, "style", node_styles);
            }
            let pb = BBox::from_points(points.iter().copied()).translate(-w / 2.0, h / 2.0);
            let bbox = pb.union(label_bbox(bw, bh, -bw / 2.0, -bh / 2.0));
            Drawn {
                g,
                bbox,
                width: f64::from(pb.w()),
                height: f64::from(pb.h()),
                isect: Isect::Polygon(points),
            }
        }
        "circle" => {
            let (label_styles, node_styles) = styles2string(spec);
            spec.label_style = label_styles.clone();
            let (g, _, bw, bh) = label_helper(ctx, dom, parent, spec, &classes, &label_styles);
            let label_radius = (bw * bw + bh * bh).sqrt() / 2.0;
            let radius = if ctx.neo() {
                label_radius + 16.0
            } else {
                label_radius + nodep / 2.0
            };
            let c = dom.prepend(g, "circle");
            dom.attr(c, "class", "basic label-container")
                .attr(c, "style", node_styles)
                .num(c, "r", radius)
                .attr(c, "cx", "0")
                .attr(c, "cy", "0");
            let r32 = radius as f32;
            let cb = BBox {
                l: -r32,
                t: -r32,
                r: -r32 + r32 * 2.0,
                b: -r32 + r32 * 2.0,
                valid: true,
            };
            let bbox = cb.union(label_bbox(bw, bh, -bw / 2.0, -bh / 2.0));
            Drawn {
                g,
                bbox,
                width: f64::from(cb.w()),
                height: f64::from(cb.h()),
                isect: Isect::Circle(radius),
            }
        }
        "stadium" => {
            let (label_styles, node_styles) = styles2string(spec);
            spec.label_style = label_styles.clone();
            let px = if ctx.neo() { 40.0 } else { nodep };
            let py = if ctx.neo() { 24.0 } else { nodep };
            let (g, _, bw, bh) = label_helper(ctx, dom, parent, spec, &classes, &label_styles);
            let h = bh + py;
            const ARC: usize = 50;
            let inscribed = h * (std::f64::consts::PI / (2.0 * (ARC as f64 - 1.0))).browser_cos();
            let cap = (0.0f64.max(inscribed.powi(2) - bh.powi(2))).sqrt();
            let w = (bw + h / 4.0 + px)
                .max(1.5 * h + (h - inscribed))
                .max(bw + px + h - cap);
            let radius = h / 2.0;
            let mut points = vec![(-w / 2.0 + radius, -h / 2.0), (w / 2.0 - radius, -h / 2.0)];
            points.extend(circle_points(
                -w / 2.0 + radius,
                0.0,
                radius,
                ARC,
                90.0,
                270.0,
            ));
            points.push((w / 2.0 - radius, h / 2.0));
            points.extend(circle_points(
                w / 2.0 - radius,
                0.0,
                radius,
                ARC,
                270.0,
                450.0,
            ));
            rough_polygon(ctx, dom, g, spec, &points, &node_styles);
            let pb = BBox::from_points(points.iter().copied());
            let bbox = pb.union(label_bbox(bw, bh, -bw / 2.0, -bh / 2.0));
            Drawn {
                g,
                bbox,
                width: f64::from(pb.w()),
                height: f64::from(pb.h()),
                isect: Isect::Polygon(points),
            }
        }
        "rect_left_inv_arrow" => {
            let (label_styles, node_styles) = styles2string(spec);
            spec.label_style = label_styles.clone();
            let lpx = if ctx.neo() { 21.0 } else { nodep };
            let lpy = if ctx.neo() { 12.0 } else { nodep };
            let (g, label_g, bw, bh) =
                label_helper(ctx, dom, parent, spec, &classes, &label_styles);
            let label_width = bw + if ctx.neo() { lpx * 2.0 } else { lpx };
            let h = (bh + if ctx.neo() { lpy * 2.0 } else { lpy }).max(spec.height.unwrap_or(0.0));
            let notch_width = h / 4.0;
            let w = label_width.max(spec.width.unwrap_or(0.0) - notch_width);
            let x = -w / 2.0;
            let y = -h / 2.0;
            let notch = y / 2.0;
            let points = vec![(x + notch, y), (x, 0.0), (x + notch, -y), (-x, -y), (-x, y)];
            let rg = rough_polygon(ctx, dom, g, spec, &points, &node_styles);
            dom.attr(
                rg,
                "transform",
                format!("translate({},0)", js_num(-notch / 2.0)),
            );
            let ltx = -notch / 2.0 - bw / 2.0;
            let lty = -(bh / 2.0);
            dom.attr(
                label_g,
                "transform",
                format!("translate({}, {})", js_num(ltx), js_num(lty)),
            );
            let pb = BBox::from_points(points.iter().copied()).translate(-notch / 2.0, 0.0);
            let bbox = pb.union(label_bbox(bw, bh, ltx, lty));
            Drawn {
                g,
                bbox,
                width: f64::from(pb.w()),
                height: f64::from(pb.h()),
                isect: Isect::Polygon(points),
            }
        }
        "block_arrow" => {
            let label_style = spec.label_style.clone();
            let (g, _, bw, bh) = label_helper(ctx, dom, parent, spec, &classes, &label_style);
            let height = bh + 2.0 * nodep;
            let midpoint = height / 2.0;
            let natural = bw + 2.0 * midpoint + nodep;
            let node_width = spec.width.unwrap_or(0.0);
            let spanning = spec.positioned && spec.width_in_columns > 1.0 && node_width > natural;
            let width = if spanning { node_width } else { natural };
            let points = arrow_points(&spec.directions, bh, nodep, width);
            let p = polygon(dom, g, width, height, &points);
            dom.attr(p, "style", spec.style.clone());
            let pb =
                BBox::from_points(points.iter().copied()).translate(-width / 2.0, height / 2.0);
            let bbox = pb.union(label_bbox(bw, bh, -bw / 2.0, -bh / 2.0));
            Drawn {
                g,
                bbox,
                width: f64::from(pb.w()),
                height: f64::from(pb.h()),
                isect: Isect::Polygon(points),
            }
        }
        _ => {
            // composite
            let classes = format!("node {} {}", spec.class, spec.class);
            let label_style = spec.label_style.clone();
            let (g, _, bw, bh) = label_helper(ctx, dom, parent, spec, &classes, &label_style);
            let half = nodep / 2.0;
            let (tw, th, x, y) = if spec.positioned {
                let tw = spec.width.unwrap_or(0.0);
                let th = spec.height.unwrap_or(0.0);
                (tw, th, -tw / 2.0, -th / 2.0)
            } else {
                (bw + nodep, bh + nodep, -bw / 2.0 - half, -bh / 2.0 - half)
            };
            let r = dom.prepend(g, "rect");
            dom.attr(r, "class", "basic cluster composite label-container")
                .attr(r, "style", spec.style.clone())
                .num(r, "rx", spec.rx)
                .num(r, "ry", spec.rx)
                .num(r, "x", x)
                .num(r, "y", y)
                .num(r, "width", tw)
                .num(r, "height", th);
            let rb = BBox::new(x, y, tw, th).shape();
            let bbox = rb.union(label_bbox(bw, bh, -bw / 2.0, -bh / 2.0));
            let (w, h) = if rb.valid {
                (f64::from(rb.w()), f64::from(rb.h()))
            } else {
                (0.0, 0.0)
            };
            Drawn {
                g,
                bbox,
                width: w,
                height: h,
                isect: Isect::Rect,
            }
        }
    }
}

/// `generateCirclePoints`.
fn circle_points(cx: f64, cy: f64, r: f64, n: usize, start: f64, end: f64) -> Vec<(f64, f64)> {
    let s = start * std::f64::consts::PI / 180.0;
    let e = end * std::f64::consts::PI / 180.0;
    let step = (e - s) / (n as f64 - 1.0);
    (0..n)
        .map(|i| {
            let a = s + i as f64 * step;
            (-(cx + r * a.browser_cos()), -(cy + r * a.browser_sin()))
        })
        .collect()
}

/// `getArrowPoints`.
fn arrow_points(dirs: &[String], bh: f64, node_padding: f64, total: f64) -> Vec<(f64, f64)> {
    let mut set = [false; 4]; // right, left, up, down
    for d in dirs {
        match d.as_str() {
            "x" => {
                set[0] = true;
                set[1] = true;
            }
            "y" => {
                set[2] = true;
                set[3] = true;
            }
            "right" => set[0] = true,
            "left" => set[1] = true,
            "up" => set[2] = true,
            "down" => set[3] = true,
            _ => {}
        }
    }
    let padding = node_padding / 2.0;
    let height = bh + 4.0 * padding;
    let m = height / 2.0;
    let w = total;
    let p = padding;
    match set {
        [true, true, true, true] => vec![
            (0.0, 0.0),
            (m, 0.0),
            (w / 2.0, 2.0 * p),
            (w - m, 0.0),
            (w, 0.0),
            (w, -height / 3.0),
            (w + 2.0 * p, -height / 2.0),
            (w, (-2.0 * height) / 3.0),
            (w, -height),
            (w - m, -height),
            (w / 2.0, -height - 2.0 * p),
            (m, -height),
            (0.0, -height),
            (0.0, (-2.0 * height) / 3.0),
            (-2.0 * p, -height / 2.0),
            (0.0, -height / 3.0),
        ],
        [true, true, true, false] => vec![
            (m, 0.0),
            (w - m, 0.0),
            (w, -height / 2.0),
            (w - m, -height),
            (m, -height),
            (0.0, -height / 2.0),
        ],
        [true, true, false, true] => vec![(0.0, 0.0), (m, -height), (w - m, -height), (w, 0.0)],
        [true, false, true, true] => vec![(0.0, 0.0), (w, -m), (w, -height + m), (0.0, -height)],
        [false, true, true, true] => vec![(w, 0.0), (0.0, -m), (0.0, -height + m), (w, -height)],
        [true, true, false, false] => vec![
            (m, 0.0),
            (m, -p),
            (w - m, -p),
            (w - m, 0.0),
            (w, -height / 2.0),
            (w - m, -height),
            (w - m, -height + p),
            (m, -height + p),
            (m, -height),
            (0.0, -height / 2.0),
        ],
        [false, false, true, true] => vec![
            (w / 2.0, 0.0),
            (0.0, -p),
            (m, -p),
            (m, -height + p),
            (0.0, -height + p),
            (w / 2.0, -height),
            (w, -height + p),
            (w - m, -height + p),
            (w - m, -p),
            (w, -p),
        ],
        [true, false, true, false] => vec![(0.0, 0.0), (w, -m), (0.0, -height)],
        [true, false, false, true] => vec![(0.0, 0.0), (w, 0.0), (0.0, -height)],
        [false, true, true, false] => vec![(w, 0.0), (0.0, -m), (w, -height)],
        [false, true, false, true] => vec![(w, 0.0), (0.0, 0.0), (w, -height)],
        [true, false, false, false] => vec![
            (m, -p),
            (m, -p),
            (w - m, -p),
            (w - m, 0.0),
            (w, -height / 2.0),
            (w - m, -height),
            (w - m, -height + p),
            (m, -height + p),
            (m, -height + p),
        ],
        [false, true, false, false] => vec![
            (m, 0.0),
            (m, -p),
            (w - m, -p),
            (w - m, -height + p),
            (m, -height + p),
            (m, -height),
            (0.0, -height / 2.0),
        ],
        [false, false, true, false] => vec![
            (m, -p),
            (m, -height + p),
            (0.0, -height + p),
            (w / 2.0, -height),
            (w, -height + p),
            (w - m, -height + p),
            (w - m, -p),
        ],
        [false, false, false, true] => vec![
            (w / 2.0, 0.0),
            (0.0, -p),
            (m, -p),
            (m, -height + p),
            (w - m, -height + p),
            (w - m, -p),
            (w, -p),
        ],
        [false, false, false, false] => vec![(0.0, 0.0)],
    }
}

// ---------------------------------------------------------------------------
// Blocks

fn spec_for(ctx: &Ctx, diagram: &Block, node: &Node, size: Option<Size>, positioned: bool) -> Spec {
    let mut class = if node.classes.is_empty() {
        "default".to_string()
    } else {
        node.classes.join(" ")
    };
    class.push_str(" flowchart-label");
    let css_compiled: Vec<String> = node
        .classes
        .iter()
        .flat_map(|c| {
            ctx.classes
                .get(c.as_str())
                .map(|s| s.to_vec())
                .unwrap_or_default()
        })
        .collect();
    let (mut radius, mut padding) = (0.0, None);
    let shape: &'static str = match node.kind.as_str() {
        "round" => {
            radius = 5.0;
            "rect"
        }
        "composite" => {
            padding = Some(0.0);
            "composite"
        }
        "diamond" => "question",
        "hexagon" => "hexagon",
        "block_arrow" => "block_arrow",
        "odd" | "rect_left_inv_arrow" => "rect_left_inv_arrow",
        "lean_right" => "lean_right",
        "lean_left" => "lean_left",
        "trapezoid" => "trapezoid",
        "inv_trapezoid" => "inv_trapezoid",
        "circle" => "circle",
        "stadium" => "stadium",
        "subroutine" => "subroutine",
        _ => "rect",
    };
    let styles = node.styles.clone().unwrap_or_default();
    let (style, label_style) = styles_from_array(&styles);
    let b = size.unwrap_or_default();
    let shape = if shape == "rect" {
        if radius != 0.0 {
            "roundedRect"
        } else {
            "squareRect"
        }
    } else {
        shape
    };
    let _ = diagram;
    Spec {
        dom_id: format!("{}-{}", ctx.svg_id, node.id),
        shape,
        label: node.label.clone(),
        rx: radius,
        class,
        css_compiled,
        css_styles: styles,
        style,
        label_style,
        width: (b.w != 0.0 && !b.w.is_nan()).then_some(b.w),
        height: (b.h != 0.0 && !b.h.is_nan()).then_some(b.h),
        wrapping: if b.w != 0.0 && !b.w.is_nan() {
            b.w
        } else {
            f64::INFINITY
        },
        positioned,
        padding: padding.unwrap_or(ctx.padding),
        width_in_columns: node.width_in_columns.unwrap_or(1.0),
        directions: node.directions.clone().unwrap_or_default(),
    }
}

/// `calculateBlockSize` for every block of the tree, in pre-order.
fn calculate_sizes(ctx: &mut Ctx, diagram: &Block, idx: usize, sizes: &mut [Option<Size>]) {
    for &c in &diagram.nodes[idx].children {
        let node = &diagram.nodes[c];
        let mut spec = spec_for(ctx, diagram, node, None, false);
        let mut scratch = Dom::new("g");
        let d = draw_node(ctx, &mut scratch, Dom::ROOT, &mut spec);
        let (w, h) = if d.bbox.valid {
            (f64::from(d.bbox.w()), f64::from(d.bbox.h()))
        } else {
            (0.0, 0.0)
        };
        sizes[c] = Some(Size {
            w,
            h,
            x: 0.0,
            y: 0.0,
        });
        calculate_sizes(ctx, diagram, c, sizes);
    }
}

fn wic(n: &Node) -> f64 {
    n.width_in_columns.unwrap_or(1.0)
}

fn set_block_sizes(
    diagram: &Block,
    idx: usize,
    sizes: &mut [Option<Size>],
    sibling_w: f64,
    sibling_h: f64,
    padding: f64,
) {
    let block = &diagram.nodes[idx];
    let has_width = sizes[idx].is_some_and(|s| s.w != 0.0 && !s.w.is_nan());
    if !has_width {
        sizes[idx] = Some(Size {
            w: sibling_w,
            h: sibling_h,
            x: 0.0,
            y: 0.0,
        });
    }
    if block.children.is_empty() {
        return;
    }
    for &c in &block.children {
        set_block_sizes(diagram, c, sizes, 0.0, 0.0, padding);
    }
    let (mut max_w, mut max_h) = (0.0f64, 0.0f64);
    for &c in &block.children {
        let child = &diagram.nodes[c];
        let s = sizes[c].unwrap_or_default();
        if child.kind == "space" {
            continue;
        }
        let nw = s.w / wic(child);
        if nw > max_w {
            max_w = nw;
        }
        if s.h > max_h {
            max_h = s.h;
        }
    }
    for &c in &block.children {
        let k = wic(&diagram.nodes[c]);
        if let Some(s) = sizes[c].as_mut() {
            s.w = max_w * k + padding * (k - 1.0);
            s.h = max_h;
            s.x = 0.0;
            s.y = 0.0;
        }
    }
    for &c in &block.children {
        set_block_sizes(diagram, c, sizes, max_w, max_h, padding);
    }
    let columns = block.columns.unwrap_or(-1.0);
    let num_items: f64 = block.children.iter().map(|&c| wic(&diagram.nodes[c])).sum();
    let mut x_size = block.children.len() as f64;
    if columns > 0.0 && columns < num_items {
        x_size = columns;
    }
    let y_size = (num_items / x_size).ceil();
    let mut width = x_size * (max_w + padding) + padding;
    let mut height = y_size * (max_h + padding) + padding;
    if width < sibling_w {
        width = sibling_w;
        height = sibling_h;
        let cw = (sibling_w - x_size * padding - padding) / x_size;
        let ch = (sibling_h - y_size * padding - padding) / y_size;
        for &c in &block.children {
            if let Some(s) = sizes[c].as_mut() {
                s.w = cw;
                s.h = ch;
                s.x = 0.0;
                s.y = 0.0;
            }
        }
    }
    let own_w = sizes[idx].map_or(0.0, |s| if s.w.is_nan() { 0.0 } else { s.w });
    if width < own_w {
        width = own_w;
        let n = block.children.len() as f64;
        let num = if columns > 0.0 { n.min(columns) } else { n };
        if num > 0.0 {
            let cw = (width - num * padding - padding) / num;
            for &c in &block.children {
                if let Some(s) = sizes[c].as_mut() {
                    s.w = cw;
                }
            }
        }
    }
    sizes[idx] = Some(Size {
        w: width,
        h: height,
        x: 0.0,
        y: 0.0,
    });
}

/// `calculateBlockPosition`.
fn block_position(columns: f64, position: f64) -> (f64, f64) {
    if columns < 0.0 {
        return (position, 0.0);
    }
    if columns == 1.0 {
        return (0.0, position);
    }
    (position % columns, (position / columns).floor())
}

fn layout_blocks(diagram: &Block, idx: usize, sizes: &mut [Option<Size>], padding: f64) {
    let block = &diagram.nodes[idx];
    let columns = block.columns.unwrap_or(-1.0);
    if block.children.is_empty() {
        return;
    }
    let mut row_heights: BTreeMap<i64, f64> = BTreeMap::new();
    let mut col_pos = 0.0;
    for &c in &block.children {
        let Some(s) = sizes[c] else { continue };
        let (_, py) = block_position(columns, col_pos);
        let cur = row_heights.get(&(py as i64)).copied().unwrap_or(0.0);
        if s.h > cur {
            row_heights.insert(py as i64, s.h);
        }
        let mut filled = wic(&diagram.nodes[c]);
        if columns > 0.0 {
            filled = filled.min(columns - col_pos % columns);
        }
        col_pos += filled;
    }
    let mut row_offsets: HashMap<i64, f64> = HashMap::new();
    let mut offset = 0.0;
    for (&row, &h) in &row_heights {
        row_offsets.insert(row, offset);
        offset += h + padding;
    }
    let parent = sizes[idx];
    let start_x = |p: Option<Size>| match p {
        Some(s) if s.x != 0.0 && !s.x.is_nan() => {
            let half = -s.w / 2.0;
            s.x + if half != 0.0 && !half.is_nan() {
                half
            } else {
                0.0
            }
        }
        _ => -padding,
    };
    let mut column_pos = 0.0;
    let mut starting_x = start_x(parent);
    let mut row_pos = 0.0;
    for &c in &block.children {
        let Some(s) = sizes[c] else { continue };
        let (_, py) = block_position(columns, column_pos);
        if py != row_pos {
            row_pos = py;
            starting_x = start_x(parent);
        }
        if let Some(p) = parent {
            let half = s.w / 2.0;
            let x = starting_x + padding + half;
            starting_x = x + half;
            let row_off = row_offsets.get(&(py as i64)).copied().unwrap_or(0.0);
            let row_h = row_heights.get(&(py as i64)).copied().unwrap_or(s.h);
            let y = p.y - p.h / 2.0 + row_off + row_h / 2.0 + padding;
            if let Some(cs) = sizes[c].as_mut() {
                cs.x = x;
                cs.y = y;
            }
        }
        layout_blocks(diagram, c, sizes, padding);
        let mut filled = wic(&diagram.nodes[c]);
        if columns > 0.0 {
            filled = filled.min(columns - column_pos % columns);
        }
        column_pos += filled;
    }
}

/// A positioned node's intersection data.
#[derive(Clone)]
struct Placed {
    isect: Isect,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Placed {
    fn intersect(&self, p: (f64, f64)) -> (f64, f64) {
        match &self.isect {
            Isect::Rect => intersect_rect(self.x, self.y, self.w, self.h, p),
            Isect::Circle(r) => intersect_ellipse(self.x, self.y, *r, *r, p),
            Isect::Polygon(points) => self.intersect_polygon(points, p),
        }
    }

    fn intersect_polygon(&self, poly: &[(f64, f64)], point: (f64, f64)) -> (f64, f64) {
        let (x1, y1) = (self.x, self.y);
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        for &(x, y) in poly {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
        }
        let left = x1 - self.w / 2.0 - min_x;
        let top = y1 - self.h / 2.0 - min_y;
        let mut hits = Vec::new();
        for i in 0..poly.len() {
            let p1 = poly[i];
            let p2 = poly[if i < poly.len() - 1 { i + 1 } else { 0 }];
            if let Some(h) = intersect_line(
                (x1, y1),
                point,
                (left + p1.0, top + p1.1),
                (left + p2.0, top + p2.1),
            ) {
                hits.push(h);
            }
        }
        if hits.is_empty() {
            return (x1, y1);
        }
        let dist = |q: &(f64, f64)| ((q.0 - point.0).powi(2) + (q.1 - point.1).powi(2)).sqrt();
        // A stable sort, as V8's `Array.prototype.sort`.
        hits.sort_by(|a, b| {
            dist(a)
                .partial_cmp(&dist(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits[0]
    }
}

fn intersect_rect(x: f64, y: f64, w: f64, h: f64, p: (f64, f64)) -> (f64, f64) {
    let dx = p.0 - x;
    let dy = p.1 - y;
    let (mut w, mut h) = (w / 2.0, h / 2.0);
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { h * dx / dy };
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { w * dy / dx };
    }
    (x + sx, y + sy)
}

fn intersect_ellipse(cx: f64, cy: f64, rx: f64, ry: f64, p: (f64, f64)) -> (f64, f64) {
    let px = cx - p.0;
    let py = cy - p.1;
    let det = (rx * rx * py * py + ry * ry * px * px).sqrt();
    let mut dx = (rx * ry * px / det).abs();
    if p.0 < cx {
        dx = -dx;
    }
    let mut dy = (rx * ry * py / det).abs();
    if p.1 < cy {
        dy = -dy;
    }
    (cx + dx, cy + dy)
}

fn intersect_line(
    p1: (f64, f64),
    p2: (f64, f64),
    q1: (f64, f64),
    q2: (f64, f64),
) -> Option<(f64, f64)> {
    let a1 = p2.1 - p1.1;
    let b1 = p1.0 - p2.0;
    let c1 = p2.0 * p1.1 - p1.0 * p2.1;
    let r3 = a1 * q1.0 + b1 * q1.1 + c1;
    let r4 = a1 * q2.0 + b1 * q2.1 + c1;
    if r3 != 0.0 && r4 != 0.0 && r3 * r4 > 0.0 {
        return None;
    }
    let a2 = q2.1 - q1.1;
    let b2 = q1.0 - q2.0;
    let c2 = q2.0 * q1.1 - q1.0 * q2.1;
    let r1 = a2 * p1.0 + b2 * p1.1 + c2;
    let r2 = a2 * p2.0 + b2 * p2.1 + c2;
    if r1.abs() < 1e-6 && r2.abs() < 1e-6 && r1 * r2 > 0.0 {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    Some(((b1 * c2 - b2 * c1) / denom, (a2 * c1 - a1 * c2) / denom))
}

#[allow(clippy::too_many_arguments)]
fn insert_blocks(
    ctx: &mut Ctx,
    diagram: &Block,
    dom: &mut Dom,
    parent: NodeId,
    idx: usize,
    sizes: &[Option<Size>],
    placed: &mut [Option<Placed>],
    bbox: &mut BBox,
    palette_len: usize,
) {
    for &c in &diagram.nodes[idx].children {
        let node = &diagram.nodes[c];
        if node.kind != "space" {
            let size = sizes[c];
            let mut spec = spec_for(ctx, diagram, node, size, true);
            let d = draw_node(ctx, dom, parent, &mut spec);
            dom.attr(d.g, "data-look", ctx.look.clone());
            if let Some(ci) = node.color_index {
                if palette_len > 0 {
                    dom.attr(d.g, "data-color-id", format!("color-{}", ci % palette_len));
                }
            }
            let s = size.unwrap_or_default();
            dom.attr(
                d.g,
                "transform",
                format!("translate({}, {})", js_num(s.x), js_num(s.y)),
            );
            *bbox = bbox.union(d.bbox.translate(s.x, s.y));
            placed[c] = Some(Placed {
                isect: d.isect,
                x: s.x,
                y: s.y,
                w: d.width,
                h: d.height,
            });
        }
        insert_blocks(
            ctx,
            diagram,
            dom,
            parent,
            c,
            sizes,
            placed,
            bbox,
            palette_len,
        );
    }
}

// ---------------------------------------------------------------------------
// Edges

/// `markerOffsets` (only `arrow_point` reaches a block edge).
fn marker_offset(arrow: &str) -> Option<f64> {
    (arrow == "arrow_point").then_some(4.0)
}

/// `getLineFunctionsWithOffset` applied to every point.
fn offset_points(points: &[(f64, f64)], edge: &Edge) -> Vec<(f64, f64)> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    let start_h = marker_offset(&edge.arrow_start);
    let end_h = marker_offset(&edge.arrow_end);
    let first = points[0];
    let last = points[n - 1];
    let dir_right = first.0.partial_cmp(&last.0) != Some(std::cmp::Ordering::Less);
    let dir_up = first.1.partial_cmp(&last.1) != Some(std::cmp::Ordering::Less);
    let angle = |a: (f64, f64), b: (f64, f64)| {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        ((dy / dx).browser_atan(), dx, dy)
    };
    let mut out = Vec::with_capacity(n);
    for (i, &d) in points.iter().enumerate() {
        // x
        let mut ox = 0.0;
        if i == 0 && start_h.is_some() {
            let (a, dx, _) = if n > 1 {
                angle(points[0], points[1])
            } else {
                (0.0, 0.0, 0.0)
            };
            ox = start_h.unwrap_or(0.0) * a.browser_cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
        } else if i == n - 1 && end_h.is_some() {
            let (a, dx, _) = if n > 1 {
                angle(points[n - 1], points[n - 2])
            } else {
                (0.0, 0.0, 0.0)
            };
            ox = end_h.unwrap_or(0.0) * a.browser_cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
        }
        let to_end = (d.0 - last.0).abs();
        let y_end = (d.1 - last.1).abs();
        let to_start = (d.0 - first.0).abs();
        let y_start = (d.1 - first.1).abs();
        if let Some(eh) = end_h {
            if to_end < eh && to_end > 0.0 && y_end < eh {
                let mut adj = eh + 1.0 - to_end;
                adj *= if dir_right { -1.0 } else { 1.0 };
                ox -= adj;
            }
        }
        if let Some(sh) = start_h {
            if to_start < sh && to_start > 0.0 && y_start < sh {
                let mut adj = sh + 1.0 - to_start;
                adj *= if dir_right { -1.0 } else { 1.0 };
                ox += adj;
            }
        }
        // y
        let mut oy = 0.0;
        if i == 0 && start_h.is_some() {
            let (a, _, dy) = if n > 1 {
                angle(points[0], points[1])
            } else {
                (0.0, 0.0, 0.0)
            };
            oy =
                start_h.unwrap_or(0.0) * a.browser_sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
        } else if i == n - 1 && end_h.is_some() {
            let (a, _, dy) = if n > 1 {
                angle(points[n - 1], points[n - 2])
            } else {
                (0.0, 0.0, 0.0)
            };
            oy = end_h.unwrap_or(0.0) * a.browser_sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
        }
        let ty_end = (d.1 - last.1).abs();
        let x_end = (d.0 - last.0).abs();
        let ty_start = (d.1 - first.1).abs();
        let x_start = (d.0 - first.0).abs();
        if let Some(eh) = end_h {
            if ty_end < eh && ty_end > 0.0 && x_end < eh {
                let mut adj = eh + 1.0 - ty_end;
                adj *= if dir_up { -1.0 } else { 1.0 };
                oy -= adj;
            }
        }
        if let Some(sh) = start_h {
            if ty_start < sh && ty_start > 0.0 && x_start < sh {
                let mut adj = sh + 1.0 - ty_start;
                adj *= if dir_up { -1.0 } else { 1.0 };
                oy += adj;
            }
        }
        out.push((d.0 + ox, d.1 + oy));
    }
    out
}

/// `fixCorners`.
fn fix_corners(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut corners = Vec::new();
    for i in 1..points.len().saturating_sub(1) {
        let (prev, cur, next) = (points[i - 1], points[i], points[i + 1]);
        if (prev.0 == cur.0
            && cur.1 == next.1
            && (cur.0 - next.0).abs() > 5.0
            && (cur.1 - prev.1).abs() > 5.0)
            || (prev.1 == cur.1
                && cur.0 == next.0
                && (cur.0 - prev.0).abs() > 5.0
                && (cur.1 - next.1).abs() > 5.0)
        {
            corners.push(i);
        }
    }
    let adjacent = |a: (f64, f64), b: (f64, f64), dist: f64| {
        let xd = b.0 - a.0;
        let yd = b.1 - a.1;
        let len = (xd * xd + yd * yd).sqrt();
        let ratio = dist / len;
        (b.0 - ratio * xd, b.1 - ratio * yd)
    };
    let mut out = Vec::new();
    for i in 0..points.len() {
        if corners.contains(&i) {
            let prev = points[i - 1];
            let next = points[i + 1];
            let corner = points[i];
            let np = adjacent(prev, corner, 5.0);
            let nn = adjacent(next, corner, 5.0);
            let xd = nn.0 - np.0;
            let yd = nn.1 - np.1;
            out.push(np);
            let a = 2.0f64.sqrt() * 2.0;
            let mut nc = corner;
            if (next.0 - prev.0).abs() > 10.0 && (next.1 - prev.1).abs() >= 10.0 {
                let r = 5.0;
                nc = if corner.0 == np.0 {
                    (
                        if xd < 0.0 { np.0 - r + a } else { np.0 + r - a },
                        if yd < 0.0 { np.1 - a } else { np.1 + a },
                    )
                } else {
                    (
                        if xd < 0.0 { np.0 - a } else { np.0 + a },
                        if yd < 0.0 { np.1 - r + a } else { np.1 + r - a },
                    )
                };
            }
            out.push(nc);
            out.push(nn);
        } else {
            out.push(points[i]);
        }
    }
    out
}

enum Seg {
    M(f64, f64),
    L(f64, f64),
    C([f64; 6]),
}

/// d3's `curveBasis`, with d3-path's three-decimal output.
fn basis(points: &[(f64, f64)]) -> (String, Vec<Seg>) {
    let mut segs = Vec::new();
    let n = points.len();
    if n == 0 {
        return (String::new(), segs);
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    let mut state = 0;
    let curve = |segs: &mut Vec<Seg>, x0: f64, y0: f64, x1: f64, y1: f64, x: f64, y: f64| {
        segs.push(Seg::C([
            (2.0 * x0 + x1) / 3.0,
            (2.0 * y0 + y1) / 3.0,
            (x0 + 2.0 * x1) / 3.0,
            (y0 + 2.0 * y1) / 3.0,
            (x0 + 4.0 * x1 + x) / 6.0,
            (y0 + 4.0 * y1 + y) / 6.0,
        ]));
    };
    for &(x, y) in points {
        match state {
            0 => {
                state = 1;
                segs.push(Seg::M(x, y));
            }
            1 => state = 2,
            2 => {
                state = 3;
                segs.push(Seg::L((5.0 * x0 + x1) / 6.0, (5.0 * y0 + y1) / 6.0));
                curve(&mut segs, x0, y0, x1, y1, x, y);
            }
            _ => curve(&mut segs, x0, y0, x1, y1, x, y),
        }
        x0 = x1;
        x1 = x;
        y0 = y1;
        y1 = y;
    }
    match state {
        3 => {
            curve(&mut segs, x0, y0, x1, y1, x1, y1);
            segs.push(Seg::L(x1, y1));
        }
        2 => segs.push(Seg::L(x1, y1)),
        _ => {}
    }
    let mut d = String::new();
    let r = |v: f64| js_num(round3(v));
    for s in &mut segs {
        match s {
            Seg::M(x, y) => {
                *x = round3(*x);
                *y = round3(*y);
                let _ = write!(d, "M{},{}", r(*x), r(*y));
            }
            Seg::L(x, y) => {
                *x = round3(*x);
                *y = round3(*y);
                let _ = write!(d, "L{},{}", r(*x), r(*y));
            }
            Seg::C(c) => {
                for v in c.iter_mut() {
                    *v = round3(*v);
                }
                let _ = write!(
                    d,
                    "C{},{},{},{},{},{}",
                    r(c[0]),
                    r(c[1]),
                    r(c[2]),
                    r(c[3]),
                    r(c[4]),
                    r(c[5])
                );
            }
        }
    }
    (d, segs)
}

/// The tight bounds of a path.
fn path_bbox(segs: &[Seg]) -> BBox {
    let mut pts: Vec<(f64, f64)> = Vec::new();
    let mut cur = (0.0, 0.0);
    for s in segs {
        match *s {
            Seg::M(x, y) | Seg::L(x, y) => {
                pts.push((x, y));
                cur = (x, y);
            }
            Seg::C(c) => {
                let p0 = cur;
                let p1 = (c[0], c[1]);
                let p2 = (c[2], c[3]);
                let p3 = (c[4], c[5]);
                pts.push(p3);
                for axis in 0..2 {
                    let g = |p: (f64, f64)| if axis == 0 { p.0 } else { p.1 };
                    let (a0, a1, a2, a3) = (g(p0), g(p1), g(p2), g(p3));
                    // Derivative coefficients: a t^2 + b t + c.
                    let a = -a0 + 3.0 * a1 - 3.0 * a2 + a3;
                    let b = 2.0 * (a0 - 2.0 * a1 + a2);
                    let cc = a1 - a0;
                    let mut roots = Vec::new();
                    if a.abs() < 1e-12 {
                        if b.abs() > 1e-12 {
                            roots.push(-cc / b);
                        }
                    } else {
                        let disc = b * b - 4.0 * a * cc;
                        if disc >= 0.0 {
                            let sq = disc.sqrt();
                            roots.push((-b + sq) / (2.0 * a));
                            roots.push((-b - sq) / (2.0 * a));
                        }
                    }
                    for t in roots {
                        if t > 0.0 && t < 1.0 {
                            let mt = 1.0 - t;
                            let at = |p: (f64, f64)| p;
                            let pt =
                                |q0: (f64, f64), q1: (f64, f64), q2: (f64, f64), q3: (f64, f64)| {
                                    (
                                        mt * mt * mt * q0.0
                                            + 3.0 * mt * mt * t * q1.0
                                            + 3.0 * mt * t * t * q2.0
                                            + t * t * t * q3.0,
                                        mt * mt * mt * q0.1
                                            + 3.0 * mt * mt * t * q1.1
                                            + 3.0 * mt * t * t * q2.1
                                            + t * t * t * q3.1,
                                    )
                                };
                            pts.push(pt(at(p0), p1, p2, p3));
                        }
                    }
                }
                cur = p3;
            }
        }
    }
    BBox::from_points(pts)
}

#[allow(clippy::too_many_arguments)]
fn insert_edges(
    ctx: &mut Ctx,
    diagram: &Block,
    dom: &mut Dom,
    parent: NodeId,
    sizes: &[Option<Size>],
    placed: &[Option<Placed>],
    by_id: &HashMap<&str, usize>,
    bbox: &mut BBox,
) {
    let id = ctx.svg_id.clone();
    for edge in &diagram.edges {
        let (Some(&si), Some(&ei)) = (by_id.get(edge.from.as_str()), by_id.get(edge.to.as_str()))
        else {
            continue;
        };
        let (Some(start), Some(end)) = (sizes[si], sizes[ei]) else {
            continue;
        };
        let mid = (
            start.x + (end.x - start.x) / 2.0,
            start.y + (end.y - start.y) / 2.0,
        );
        let original = [(start.x, start.y), mid, (end.x, end.y)];
        let mut points: Vec<(f64, f64)> = original.to_vec();
        if let (Some(tail), Some(head)) = (&placed[si], &placed[ei]) {
            let inner = points[1..points.len() - 1].to_vec();
            let first = tail.intersect(inner[0]);
            let last = head.intersect(inner[inner.len() - 1]);
            points = std::iter::once(first)
                .chain(inner)
                .chain(std::iter::once(last))
                .collect();
        }
        let json = format!(
            "[{}]",
            points
                .iter()
                .map(|(x, y)| format!("{{\"x\":{},\"y\":{}}}", json_num(*x), json_num(*y)))
                .collect::<Vec<_>>()
                .join(",")
        );
        let line: Vec<(f64, f64)> = points.iter().copied().filter(|p| !p.1.is_nan()).collect();
        let line = fix_corners(&line);
        let line = offset_points(&line, edge);
        let (d, segs) = basis(&line);
        let thickness = if edge.thickness == "thick" {
            "edge-thickness-thick"
        } else {
            "edge-thickness-normal"
        };
        let pattern = if edge.pattern == "dotted" {
            "edge-pattern-dotted"
        } else {
            "edge-pattern-solid"
        };
        let stroke_classes = format!(
            "{} {}",
            match edge.thickness.as_str() {
                "thick" => "edge-thickness-thick",
                "invisible" => "edge-thickness-invisible",
                _ => "edge-thickness-normal",
            },
            match edge.pattern.as_str() {
                "dotted" => "edge-pattern-dotted",
                "dashed" => "edge-pattern-dashed",
                _ => "edge-pattern-solid",
            }
        );
        let prefixed = format!("{id}-{}", edge.id);
        let path = dom.append(parent, "path");
        dom.attr(path, "d", d)
            .attr(path, "id", format!("{id}-{prefixed}"))
            .attr(
                path,
                "class",
                format!("{stroke_classes} {thickness} {pattern} flowchart-link LS-a1 LE-b1"),
            )
            .attr(path, "style", "undefined;;;undefined")
            .attr(path, "data-edge", "true")
            .attr(path, "data-et", "edge")
            .attr(path, "data-id", prefixed.clone())
            .attr(path, "data-points", base64(json.as_bytes()));
        let marker = |kind: &str| match kind {
            "arrow_point" => Some("point"),
            "arrow_circle" => Some("circle"),
            "arrow_cross" => Some("cross"),
            _ => None,
        };
        if let Some(m) = marker(&edge.arrow_start) {
            dom.attr(path, "marker-start", format!("url(#{id}_block-{m}Start)"));
        }
        if let Some(m) = marker(&edge.arrow_end) {
            dom.attr(path, "marker-end", format!("url(#{id}_block-{m}End)"));
        }
        *bbox = bbox.union(path_bbox(&segs));
        if let Some(label) = &edge.label {
            let el = dom.append(parent, "g");
            dom.attr(el, "class", "edgeLabel");
            let lg = dom.append(el, "g");
            dom.attr(lg, "class", "label")
                .attr(lg, "data-id", edge.id.clone());
            let (w, h) = html_label(ctx, dom, lg, label, "", 200.0, false);
            dom.attr(
                lg,
                "transform",
                format!("translate({}, {})", js_num(-w / 2.0), js_num(-h / 2.0)),
            );
            dom.attr(
                el,
                "transform",
                format!("translate({}, {})", js_num(mid.0), js_num(mid.1)),
            );
            *bbox = bbox.union(label_bbox(w, h, -w / 2.0, -h / 2.0).translate(mid.0, mid.1));
        }
    }
}

// ---------------------------------------------------------------------------
// Entry point

/// Renders a block diagram as Mermaid 12.3's `blockRenderer` draws it.
pub fn render(diagram: &Block, options: &RenderOptions) -> String {
    let config = &diagram.config;
    let theme = Theme::resolve(config, "block");
    let id = options.id_prefix.clone();
    let svg_id = crate::css::id_selector(&id);
    let look = config.look.clone().unwrap_or_else(|| "classic".into());
    let style_options = StyleOptions {
        theme: &theme,
        look: &look,
        svg_id: &svg_id,
    };
    let diagram_css = fill(STYLES, &style_options, &mut |e| match e {
        "genColor(options)" => gen_color(&theme, &look),
        "options.nodeTextColor || options.textColor" => match theme.get("nodeTextColor") {
            v if v.truthy() => v.to_js_string(),
            _ => theme.s("textColor"),
        },
        "options.strokeWidth ?? 1" => match theme.get("strokeWidth") {
            v if v.is_nullish() => "1".into(),
            v => v.to_js_string(),
        },
        "fade(options.mainBkg, 0.5)" => fade(&theme.s("mainBkg"), 0.5),
        "fade(options.clusterBkg, 0.5)" => fade(&theme.s("clusterBkg"), 0.5),
        "fade(options.clusterBorder, 0.2)" => fade(&theme.s("clusterBorder"), 0.2),
        "getIconStyles()" => ICON_STYLES.to_string(),
        e => panic!("unhandled block style expression {e}"),
    });
    let mut user = user_styles(config);
    user.push_str(&class_rules(diagram));
    let css = stylesheet(&style_options, &diagram_css, &user);

    let padding = config
        .lookup("block", "padding")
        .and_then(Value::as_f64)
        .unwrap_or(8.0);
    let use_max_width = config
        .lookup("block", "useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let font_size = parse_font_size(&theme.get("fontSize")).unwrap_or(16.0);
    let mut ctx = Ctx {
        theme: &theme,
        look: look.clone(),
        font_size,
        padding,
        svg_id: id.clone(),
        classes: diagram
            .classes
            .iter()
            .map(|c| (c.id.as_str(), c.styles.as_slice()))
            .collect(),
        seed: config.hand_drawn_seed(),
    };

    let mut dom = doc::root(&id);
    // insertLookDefs
    let flood = if theme.name.contains("dark") {
        "#FFFFFF"
    } else {
        "#000000"
    };
    for (suffix, size, offset) in [
        ("drop-shadow", "130%", "4"),
        ("drop-shadow-small", "150%", "2"),
    ] {
        let defs = dom.append(Dom::ROOT, "defs");
        let f = dom.append(defs, "filter");
        dom.attr(f, "id", format!("{id}-{suffix}"))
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
        for (offset, key) in [("0%", "gradientStart"), ("100%", "gradientStop")] {
            let s = dom.append(g, "stop");
            dom.attr(s, "offset", offset)
                .attr(s, "stop-color", theme.s(key))
                .attr(s, "stop-opacity", "1");
        }
    }
    let mut markers_id = String::new();
    crate::dom::escape_attr(&id, &mut markers_id);
    dom.append_raw(Dom::ROOT, MARKERS.replace("{ID}", &markers_id));
    let nodes_g = dom.append(Dom::ROOT, "g");
    dom.attr(nodes_g, "class", "block");

    let n = diagram.nodes.len();
    let mut sizes: Vec<Option<Size>> = vec![None; n];
    calculate_sizes(&mut ctx, diagram, diagram.root, &mut sizes);
    set_block_sizes(diagram, diagram.root, &mut sizes, 0.0, 0.0, padding);
    layout_blocks(diagram, diagram.root, &mut sizes, padding);

    let palette_len = palette(&theme).map_or(0, |p| p.len());
    let mut placed: Vec<Option<Placed>> = vec![None; n];
    let mut bbox = BBox::default();
    insert_blocks(
        &mut ctx,
        diagram,
        &mut dom,
        nodes_g,
        diagram.root,
        &sizes,
        &mut placed,
        &mut bbox,
        palette_len,
    );
    let by_id: HashMap<&str, usize> = diagram
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.registered)
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    insert_edges(
        &mut ctx, diagram, &mut dom, nodes_g, &sizes, &placed, &by_id, &mut bbox,
    );

    let (bx, by, bw, bh) = if bbox.valid {
        (
            f64::from(bbox.l),
            f64::from(bbox.t),
            f64::from(bbox.w()),
            f64::from(bbox.h()),
        )
    } else {
        (0.0, 0.0, 0.0, 0.0)
    };
    let magic = (0.125 * (bw / bh)).round().max(1.0);
    let magic = if magic.is_nan() { 1.0 } else { magic };
    let height = bh + magic + 10.0;
    let width = bw + 10.0;
    doc::configure_size(&mut dom, js_num(height), js_num(width), use_max_width);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(bx - 5.0),
            js_num(by - 5.0),
            js_num(bw + 10.0),
            js_num(bh + 10.0)
        ),
    );
    doc::finish(dom, &id, "block", None, None, css)
}
