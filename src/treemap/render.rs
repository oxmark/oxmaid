//! Mermaid 12.3's treemap renderer (`diagrams/treemap/renderer.ts`), ported
//! step by step: same DOM order, attribute order and number arithmetic.

use super::geometry::{breadth_first, layout, pre_order, HNode};
use super::Treemap;
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, normalize_color, Dom};
use crate::styles::{fill_with, stylesheet, user_styles, StyleOptions};
use crate::text::{arial_bbox_metrics, arial_bbox_width, arial_width, ArialRun, FontStyle};
use crate::theme::{Theme, V};
use crate::RenderOptions;
use std::collections::HashMap;

const SECTION_HEADER_HEIGHT: f64 = 25.0;

const STYLES: &str = r#"
  .treemapNode.section {
    stroke: ${options.sectionStrokeColor};
    stroke-width: ${options.sectionStrokeWidth};
    fill: ${options.sectionFillColor};
  }
  .treemapNode.leaf {
    stroke: ${options.leafStrokeColor};
    stroke-width: ${options.leafStrokeWidth};
    fill: ${options.leafFillColor};
  }
  .treemapLabel {
    fill: ${labelColor};
    font-size: ${options.labelFontSize};
  }
  .treemapValue {
    fill: ${valueColor};
    font-size: ${options.valueFontSize};
  }
  .treemapTitle {
    fill: ${titleColor};
    font-size: ${options.titleFontSize};
  }
  "#;

/// d3's `scaleOrdinal` with an implicit domain.
struct Ordinal {
    range: Vec<V>,
    index: HashMap<String, usize>,
}

impl Ordinal {
    fn new(range: Vec<V>) -> Self {
        Ordinal {
            range,
            index: HashMap::new(),
        }
    }
    fn get(&mut self, key: &str) -> V {
        let n = self.index.len();
        let i = *self.index.entry(key.to_string()).or_insert(n);
        self.range[i % self.range.len()].clone()
    }
}

/// An inline `style` attribute as Chromium keeps it: the source text until
/// the CSS object model changes it, then its serialization.
struct InlineStyle {
    raw: String,
    decls: Option<Vec<(String, String, bool)>>,
    dirty: bool,
}

impl InlineStyle {
    fn new(raw: String) -> Self {
        InlineStyle {
            raw,
            decls: None,
            dirty: false,
        }
    }

    fn parsed(&mut self) -> &mut Vec<(String, String, bool)> {
        if self.decls.is_none() {
            let mut list: Vec<(String, String, bool)> = Vec::new();
            for part in self.raw.split(';') {
                let Some((k, v)) = part.split_once(':') else {
                    continue;
                };
                let name = k.trim().to_ascii_lowercase();
                let mut value = v.trim();
                let mut important = false;
                if let Some(i) = value.to_ascii_lowercase().rfind("!important") {
                    if value[i + "!important".len()..].trim().is_empty() {
                        important = true;
                        value = value[..i].trim_end();
                    }
                }
                if name.is_empty() || value.is_empty() {
                    continue;
                }
                list.push((name, css_value(value), important));
            }
            // Chromium keeps the last declaration of each property, the
            // important ones after the others.
            let mut out = Vec::new();
            for important in [false, true] {
                for (i, d) in list.iter().enumerate() {
                    if d.2 != important {
                        continue;
                    }
                    let later = list[i + 1..].iter().any(|e| e.0 == d.0 && e.2 == d.2)
                        || (!important && list.iter().any(|e| e.0 == d.0 && e.2));
                    if !later {
                        out.push(d.clone());
                    }
                }
            }
            self.decls = Some(out);
        }
        self.decls.as_mut().expect("parsed")
    }

    fn get(&mut self, name: &str) -> Option<String> {
        self.parsed()
            .iter()
            .find(|d| d.0 == name)
            .map(|d| d.1.clone())
    }

    /// `style.setProperty(name, value)`.
    fn set(&mut self, name: &str, value: &str) {
        let value = css_value(value);
        let decls = self.parsed();
        match decls.iter_mut().find(|d| d.0 == name) {
            Some(d) if d.1 == value && !d.2 => return,
            Some(d) => {
                d.1 = value;
                d.2 = false;
            }
            None => decls.push((name.to_string(), value, false)),
        }
        self.dirty = true;
    }

    fn text(&self) -> String {
        if !self.dirty {
            return self.raw.clone();
        }
        let decls = self.decls.as_ref().expect("parsed");
        decls
            .iter()
            .map(|(k, v, i)| format!("{k}: {v}{};", if *i { " !important" } else { "" }))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// A declaration value as the CSS object model serializes it.
fn css_value(v: &str) -> String {
    let v = v.trim();
    // Chromium keeps color keywords and serializes hex colors as `rgb()`.
    match v.starts_with('#') {
        true => normalize_color(v).unwrap_or_else(|| v.to_string()),
        false => v.to_string(),
    }
}

/// `styles2String({ cssCompiledStyles })`: `(labelStyles, nodeStyles,
/// borderStyles)`.
fn styles2string(styles: Option<&[String]>) -> (String, String, Vec<String>) {
    let mut map: Vec<(String, Option<String>)> = Vec::new();
    for s in styles.unwrap_or_default() {
        let mut parts = s.split(':');
        let key = parts.next().unwrap_or_default().trim().to_string();
        let value = parts.next().map(|v| v.trim().to_string());
        match map.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => map.push((key, value)),
        }
    }
    let (mut label, mut node, mut border) = (Vec::new(), Vec::new(), Vec::new());
    for (k, v) in map {
        let joined = format!("{k}:{} !important", v.unwrap_or_default());
        if is_label_style(&k) {
            label.push(joined);
        } else {
            if k.contains("stroke") {
                border.push(joined.clone());
            }
            node.push(joined);
        }
    }
    (label.join(";"), node.join(";"), border)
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

/// `getComputedTextLength()` of a line in Arial (the Trebuchet fallback).
fn text_length(text: &str, size: f64, bold: bool) -> f64 {
    let style = if bold {
        FontStyle::Bold
    } else {
        FontStyle::Regular
    };
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    arial_width(&collapsed, size, style)
}

/// The longest start of `text` that fits in `available` with `...` after it,
/// or `...` alone, or nothing. `text` itself does not fit.
///
/// Mermaid removes one UTF-16 unit at a time and measures again. This measures
/// every start in one pass over the text.
fn shorten(text: &str, available: f64) -> Option<String> {
    // Widths as `text_length` measures them: outer white space dropped, inner
    // white space collapsed.
    let mut run = ArialRun::new(FontStyle::Bold);
    let (mut started, mut space) = (false, false);
    let fits = |run: &ArialRun, space: bool, tail: &str| {
        let mut run = run.clone();
        if space {
            run.push(" ");
        }
        run.push(tail);
        run.width(12.0) <= available
    };
    let mut best = fits(&run, false, "...").then(|| "...".to_string());
    let mut cut = None;
    for (i, c) in text.char_indices() {
        // Half a surrogate pair, which JavaScript can keep, measures (and
        // here is written) as U+FFFD.
        if c.len_utf16() == 2 && fits(&run, space, "\u{FFFD}...") {
            cut = Some((i, "\u{FFFD}..."));
        }
        if c.is_whitespace() {
            space = started;
        } else {
            if space {
                run.push(" ");
            }
            run.push(c.encode_utf8(&mut [0; 4]));
            (started, space) = (true, false);
        }
        let end = i + c.len_utf8();
        if end < text.len() && fits(&run, space, "...") {
            cut = Some((end, "..."));
        }
    }
    if let Some((end, tail)) = cut {
        best = Some(format!("{}{tail}", &text[..end]));
    }
    best
}

/// JavaScript's `parseInt(s, 10)` / `parseFloat(s)` of a CSS length.
fn parse_px(s: &str) -> f64 {
    let t = s.trim_start();
    let end = t
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(t.len());
    t[..end].parse().unwrap_or(f64::NAN)
}

struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Bounds {
    fn add(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.x0 = self.x0.min(x0);
        self.y0 = self.y0.min(y0);
        self.x1 = self.x1.max(x1);
        self.y1 = self.y1.max(y1);
    }
}

/// Renders a treemap like Mermaid 12.3.
pub fn render(chart: &Treemap, options: &RenderOptions) -> String {
    let config = &chart.config;
    let raw = config.raw.as_ref();
    let setting = |key: &str| raw.and_then(|r| r.path(&format!("treemap.{key}")));
    let num = |key: &str| setting(key).and_then(Value::as_f64);
    let flag = |key: &str, default: bool| setting(key).and_then(Value::as_bool).unwrap_or(default);
    let inner_padding = num("padding").unwrap_or(10.0);
    let title = chart.title.as_deref().filter(|t| !t.is_empty());
    let theme = Theme::resolve(config, "treemap");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };

    let title_height = if title.is_some() { 30.0 } else { 0.0 };
    // Mermaid's defaults: nodeWidth 100, nodeHeight 40.
    let width = num("nodeWidth")
        .filter(|&w| w != 0.0 && !w.is_nan())
        .map_or(1000.0, |w| w * 10.0);
    let height = num("nodeHeight")
        .filter(|&h| h != 0.0 && !h.is_nan())
        .map_or(400.0, |h| h * 10.0);
    let svg_width = width;
    let svg_height = height + title_height;
    let use_max_width = flag("useMaxWidth", true);

    let mut dom = doc::root(id);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("0 0 {} {}", js_num(svg_width), js_num(svg_height)),
    );
    doc::configure_size(
        &mut dom,
        js_num(svg_height),
        js_num(svg_width),
        use_max_width,
    );

    let value_format = setting("valueFormat")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(",")
        .to_string();
    let format = |v: f64| format_value(v, &value_format);

    let scale = |prefix: &str, first: Option<&str>| {
        let mut range: Vec<V> = first.map(V::str).into_iter().collect();
        range.extend((0..12).map(|i| theme.get(&format!("{prefix}{i}"))));
        Ordinal::new(range)
    };
    let mut color_scale = scale("cScale", Some("transparent"));
    let mut color_scale_peer = scale("cScalePeer", Some("transparent"));
    let mut color_scale_label = scale("cScaleLabel", None);

    let mut bounds: Option<Bounds> = None;
    let mut include = |x0: f64, y0: f64, x1: f64, y1: f64| match &mut bounds {
        Some(b) => b.add(x0, y0, x1, y1),
        None => bounds = Some(Bounds { x0, y0, x1, y1 }),
    };

    if let Some(title) = title {
        let t = dom.append(Dom::ROOT, "text");
        dom.num(t, "x", svg_width / 2.0)
            .num(t, "y", title_height / 2.0)
            .attr(t, "class", "treemapTitle")
            .attr(t, "text-anchor", "middle")
            .attr(t, "dominant-baseline", "middle")
            .text(t, title.to_string());
        let w = arial_bbox_width(title, 14.0);
        // Chromium's box of a 14px Liberation Sans line centered on y = 15.
        let top = title_height / 2.0 - 9.296875;
        include(
            svg_width / 2.0 - w / 2.0,
            top,
            svg_width / 2.0 + w / 2.0,
            top + 16.0,
        );
    }

    let g = dom.append(Dom::ROOT, "g");
    dom.attr(
        g,
        "transform",
        format!("translate(0, {})", js_num(title_height)),
    )
    .attr(g, "class", "treemapContainer");

    let h = layout(&chart.nodes, width, height, inner_padding);
    let name = |n: &HNode| n.data.map_or("", |d| chart.nodes[d].name.as_str());
    let class_styles = |n: &HNode| -> Option<Vec<String>> {
        let sel = n.data.and_then(|d| chart.nodes[d].class.as_deref())?;
        let styles = chart
            .classes
            .iter()
            .find(|(c, _)| c == sel)
            .map(|(_, s)| s.clone())
            .unwrap_or_default();
        (!styles.is_empty()).then_some(styles)
    };
    let show_values = setting("showValues").and_then(Value::as_bool) != Some(false);

    // Sections (branch nodes, breadth first).
    let branches: Vec<usize> = breadth_first(&h)
        .into_iter()
        .filter(|&i| !h[i].children.is_empty())
        .collect();
    let groups: Vec<_> = branches
        .iter()
        .map(|&i| {
            let s = dom.append(g, "g");
            dom.attr(s, "class", "treemapSection").attr(
                s,
                "transform",
                format!("translate({},{})", js_num(h[i].x0), js_num(h[i].y0)),
            );
            s
        })
        .collect();
    for (k, &i) in branches.iter().enumerate() {
        let n = &h[i];
        let r = dom.append(groups[k], "rect");
        dom.num(r, "width", n.x1 - n.x0)
            .num(r, "height", SECTION_HEADER_HEIGHT)
            .attr(r, "class", "treemapSectionHeader")
            .attr(r, "fill", "none")
            .attr(r, "fill-opacity", "0.6")
            .attr(r, "stroke-width", "0.6")
            .attr(r, "style", if n.depth == 0 { "display: none;" } else { "" });
        if n.depth != 0 {
            include(n.x0, n.y0 + title_height, n.x1, n.y0 + title_height + 25.0);
        }
    }
    for (k, &i) in branches.iter().enumerate() {
        let n = &h[i];
        let c = dom.append(groups[k], "clipPath");
        dom.attr(c, "id", format!("clip-section-{id}-{k}"));
        let r = dom.append(c, "rect");
        dom.num(r, "width", (n.x1 - n.x0 - 12.0).max(0.0))
            .num(r, "height", SECTION_HEADER_HEIGHT);
    }
    let rects: Vec<_> = branches
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let n = &h[i];
            let r = dom.append(groups[k], "rect");
            dom.num(r, "width", n.x1 - n.x0)
                .num(r, "height", n.y1 - n.y0)
                .attr(r, "class", format!("treemapSection section{k}"));
            r
        })
        .collect();
    let set_color = |dom: &mut Dom, el, attr: &'static str, v: V| {
        if !v.is_nullish() {
            dom.attr(el, attr, v.to_js_string());
        }
    };
    for (k, &i) in branches.iter().enumerate() {
        let v = color_scale.get(name(&h[i]));
        set_color(&mut dom, rects[k], "fill", v);
        dom.attr(rects[k], "fill-opacity", "0.6");
    }
    for (k, &i) in branches.iter().enumerate() {
        let v = color_scale_peer.get(name(&h[i]));
        set_color(&mut dom, rects[k], "stroke", v);
    }
    for (k, &i) in branches.iter().enumerate() {
        let n = &h[i];
        dom.attr(rects[k], "stroke-width", "2")
            .attr(rects[k], "stroke-opacity", "0.4");
        let style = if n.depth == 0 {
            "display: none;".to_string()
        } else {
            let (_, node, border) = styles2string(class_styles(n).as_deref());
            format!("{node};{}", border.join(";"))
        };
        dom.attr(rects[k], "style", style);
        if n.depth != 0 {
            include(n.x0, n.y0 + title_height, n.x1, n.y1 + title_height);
        }
    }
    // Section labels.
    let labels: Vec<_> = branches
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let n = &h[i];
            let t = dom.append(groups[k], "text");
            dom.attr(t, "class", "treemapSectionLabel")
                .attr(t, "x", "6")
                .num(t, "y", SECTION_HEADER_HEIGHT / 2.0)
                .attr(t, "dominant-baseline", "middle")
                .text(t, if n.depth == 0 { "" } else { name(n) }.to_string());
            t
        })
        .collect();
    for (k, &i) in branches.iter().enumerate() {
        let n = &h[i];
        dom.attr(labels[k], "font-weight", "bold").attr(
            labels[k],
            "clip-path",
            format!("url(#clip-section-{id}-{k})"),
        );
        let style = if n.depth == 0 {
            "display: none;".to_string()
        } else {
            let color = color_scale_label.get(name(n)).to_js_string();
            let (label, _, _) = styles2string(class_styles(n).as_deref());
            format!(
                "dominant-baseline: middle; font-size: 12px; fill:{color}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;{}",
                label.replacen("color:", "fill:", 1)
            )
        };
        dom.attr(labels[k], "style", style);
    }
    for (k, &i) in branches.iter().enumerate() {
        let n = &h[i];
        if n.depth == 0 {
            continue;
        }
        let original = name(n);
        let total = n.x1 - n.x0;
        let space = if show_values && n.value != 0.0 && !n.value.is_nan() {
            total - 10.0 - 30.0 - 10.0 - 6.0
        } else {
            total - 6.0 - 6.0
        };
        let available = space.max(15.0);
        let length = |s: &str| text_length(s, 12.0, true);
        let mut shown = original.to_string();
        if length(original) > available {
            shown = shorten(original, available).unwrap_or_default();
        }
        let w = arial_bbox_width(&shown, 12.0);
        if !shown.is_empty() {
            include(
                n.x0 + 6.0,
                n.y0 + title_height,
                n.x0 + 6.0 + w,
                n.y0 + title_height,
            );
        }
        dom.text(labels[k], shown);
    }
    if show_values {
        let values: Vec<_> = branches
            .iter()
            .enumerate()
            .map(|(k, &i)| {
                let n = &h[i];
                let t = dom.append(groups[k], "text");
                let text = if n.value != 0.0 && !n.value.is_nan() {
                    format(n.value)
                } else {
                    String::new()
                };
                dom.attr(t, "class", "treemapSectionValue")
                    .num(t, "x", n.x1 - n.x0 - 10.0)
                    .num(t, "y", SECTION_HEADER_HEIGHT / 2.0)
                    .attr(t, "text-anchor", "end")
                    .attr(t, "dominant-baseline", "middle")
                    .text(t, text.clone())
                    .attr(t, "font-style", "italic");
                if n.depth != 0 && !text.is_empty() {
                    let right = n.x1 - 10.0;
                    let w = arial_bbox_width(&text, 10.0);
                    include(right - w, n.y0 + title_height, right, n.y0 + title_height);
                }
                t
            })
            .collect();
        for (k, &i) in branches.iter().enumerate() {
            let n = &h[i];
            let style = if n.depth == 0 {
                "display: none;".to_string()
            } else {
                let color = color_scale_label.get(name(n)).to_js_string();
                let (label, _, _) = styles2string(class_styles(n).as_deref());
                format!(
                    "text-anchor: end; dominant-baseline: middle; font-size: 10px; fill:{color}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;{}",
                    label.replacen("color:", "fill:", 1)
                )
            };
            dom.attr(values[k], "style", style);
        }
    }

    // Leaves (pre-order).
    let leaves: Vec<usize> = pre_order(&h)
        .into_iter()
        .filter(|&i| h[i].children.is_empty())
        .collect();
    let complex = leaves.len() > 20;
    let base_label = if complex { 16.0 } else { 38.0 };
    let base_value = if complex { 14.0 } else { 28.0 };
    let min_label = if complex { 4.0 } else { 8.0 };
    let min_value = if complex { 4.0 } else { 6.0 };
    let label_padding = if complex { 2.0 } else { 4.0 };
    let min_display = if complex { 8.0 } else { 10.0 };
    let spacing = if complex { 1.0 } else { 2.0 };

    let cells: Vec<_> = leaves
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let n = &h[i];
            let c = dom.append(g, "g");
            let class = n
                .data
                .and_then(|d| chart.nodes[d].class.as_deref())
                .filter(|c| !c.is_empty())
                .map_or(String::new(), |c| format!(" {c}"));
            dom.attr(
                c,
                "class",
                format!("treemapNode treemapLeafGroup leaf{k}{class}x"),
            )
            .attr(
                c,
                "transform",
                format!("translate({},{})", js_num(n.x0), js_num(n.y0)),
            );
            c
        })
        .collect();
    let parent_name = |n: &HNode| match n.parent {
        Some(p) => name(&h[p]).to_string(),
        None => name(n).to_string(),
    };
    let leaf_rects: Vec<_> = leaves
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let n = &h[i];
            let r = dom.append(cells[k], "rect");
            dom.num(r, "width", n.x1 - n.x0)
                .num(r, "height", n.y1 - n.y0)
                .attr(r, "class", "treemapLeaf");
            include(n.x0, n.y0 + title_height, n.x1, n.y1 + title_height);
            r
        })
        .collect();
    for (k, &i) in leaves.iter().enumerate() {
        let v = color_scale.get(&parent_name(&h[i]));
        set_color(&mut dom, leaf_rects[k], "fill", v);
    }
    for (k, &i) in leaves.iter().enumerate() {
        let (_, node, _) = styles2string(class_styles(&h[i]).as_deref());
        dom.attr(leaf_rects[k], "style", node)
            .attr(leaf_rects[k], "fill-opacity", "0.3");
    }
    for (k, &i) in leaves.iter().enumerate() {
        let v = color_scale.get(&parent_name(&h[i]));
        set_color(&mut dom, leaf_rects[k], "stroke", v);
        dom.attr(leaf_rects[k], "stroke-width", "3");
    }
    for (k, &i) in leaves.iter().enumerate() {
        let n = &h[i];
        let c = dom.append(cells[k], "clipPath");
        dom.attr(c, "id", format!("clip-{id}-{k}"));
        let r = dom.append(c, "rect");
        dom.num(r, "width", (n.x1 - n.x0 - 4.0).max(0.0)).num(
            r,
            "height",
            (n.y1 - n.y0 - 4.0).max(0.0),
        );
    }
    let mut label_styles = Vec::new();
    let leaf_labels: Vec<_> = leaves
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let n = &h[i];
            let t = dom.append(cells[k], "text");
            dom.attr(t, "class", "treemapLabel")
                .num(t, "x", (n.x1 - n.x0) / 2.0)
                .num(t, "y", (n.y1 - n.y0) / 2.0);
            t
        })
        .collect();
    for (k, &i) in leaves.iter().enumerate() {
        let n = &h[i];
        let color = color_scale_label.get(name(n)).to_js_string();
        let (label, _, _) = styles2string(class_styles(n).as_deref());
        let style = format!(
            "text-anchor: middle; dominant-baseline: middle; font-size: {}px;fill:{color};{}",
            js_num(base_label),
            label.replacen("color:", "fill:", 1)
        );
        dom.attr(leaf_labels[k], "style", style.clone());
        label_styles.push(InlineStyle::new(style));
    }
    for (k, &i) in leaves.iter().enumerate() {
        dom.attr(leaf_labels[k], "clip-path", format!("url(#clip-{id}-{k})"))
            .text(leaf_labels[k], name(&h[i]).to_string());
    }
    let mut label_shown = vec![false; leaves.len()];
    for (k, &i) in leaves.iter().enumerate() {
        let n = &h[i];
        let style = &mut label_styles[k];
        let node_width = n.x1 - n.x0;
        let node_height = n.y1 - n.y0;
        let available_width = node_width - 2.0 * label_padding;
        let available_height = node_height - 2.0 * label_padding;
        let text = name(n);
        if available_width < min_display || available_height < min_display {
            style.set("display", "none");
            continue;
        }
        let mut size = style
            .get("font-size")
            .map_or(f64::NAN, |s| parse_px(&s).trunc());
        let value_size = |s: f64| (s * 0.6).round().min(base_value).max(min_value);
        while text_length(text, size, false) > available_width && size > min_label {
            size -= 1.0;
            style.set("font-size", &format!("{}px", js_num(size)));
        }
        let mut prospective = value_size(size);
        let mut combined = size + spacing + prospective;
        while combined > available_height && size > min_label {
            size -= 1.0;
            prospective = value_size(size);
            if prospective < min_value && size == min_label {
                break;
            }
            style.set("font-size", &format!("{}px", js_num(size)));
            combined = size + spacing + prospective;
        }
        style.set("font-size", &format!("{}px", js_num(size)));
        let hidden = if complex {
            size < min_label || available_height < min_label
        } else {
            text_length(text, size, false) > available_width
                || size < min_label
                || available_height < size
        };
        if hidden {
            style.set("display", "none");
        } else {
            label_shown[k] = true;
            let cx = n.x0 + node_width / 2.0;
            let cy = n.y0 + title_height + node_height / 2.0;
            let (x0, x1) = middle_extent(text, size, cx);
            include(x0, cy, x1, cy);
        }
    }
    for (k, style) in label_styles.iter().enumerate() {
        dom.attr(leaf_labels[k], "style", style.text());
    }

    if show_values {
        let mut value_styles = Vec::new();
        let leaf_values: Vec<_> = leaves
            .iter()
            .enumerate()
            .map(|(k, &i)| {
                let n = &h[i];
                let t = dom.append(cells[k], "text");
                dom.attr(t, "class", "treemapValue")
                    .num(t, "x", (n.x1 - n.x0) / 2.0)
                    .num(t, "y", (n.y1 - n.y0) / 2.0);
                t
            })
            .collect();
        for (k, &i) in leaves.iter().enumerate() {
            let n = &h[i];
            let color = color_scale_label.get(name(n)).to_js_string();
            let (label, _, _) = styles2string(class_styles(n).as_deref());
            let style = format!(
                "text-anchor: middle; dominant-baseline: hanging; font-size: {}px;fill:{color};{}",
                js_num(base_value),
                label.replacen("color:", "fill:", 1)
            );
            dom.attr(leaf_values[k], "style", style.clone());
            value_styles.push(InlineStyle::new(style));
        }
        let texts: Vec<String> = leaves
            .iter()
            .enumerate()
            .map(|(k, &i)| {
                let v = h[i].value;
                let text = if v != 0.0 && !v.is_nan() {
                    format(v)
                } else {
                    String::new()
                };
                dom.attr(leaf_values[k], "clip-path", format!("url(#clip-{id}-{k})"))
                    .text(leaf_values[k], text.clone());
                text
            })
            .collect();
        for (k, &i) in leaves.iter().enumerate() {
            let n = &h[i];
            let style = &mut value_styles[k];
            let label_style = &mut label_styles[k];
            if label_style.get("display").as_deref() == Some("none") {
                style.set("display", "none");
                continue;
            }
            let final_label = label_style
                .get("font-size")
                .map_or(f64::NAN, |s| parse_px(&s));
            let actual = (final_label * 0.6).round().min(base_value).max(min_value);
            style.set("font-size", &format!("{}px", js_num(actual)));
            let center = (n.y1 - n.y0) / 2.0;
            let top = center + final_label / 2.0 + spacing;
            dom.num(leaf_values[k], "y", top);
            let node_width = n.x1 - n.x0;
            let max_bottom = (n.y1 - n.y0) - 4.0;
            let available = node_width - 2.0 * label_padding;
            if text_length(&texts[k], actual, false) > available
                || top + actual > max_bottom
                || actual < min_value
            {
                style.set("display", "none");
            } else if !texts[k].is_empty() && label_shown[k] {
                let cx = n.x0 + node_width / 2.0;
                let y = n.y0 + title_height + top;
                let (x0, x1) = middle_extent(&texts[k], actual, cx);
                include(x0, y, x1, y);
            }
        }
        for (k, style) in value_styles.iter().enumerate() {
            dom.attr(leaf_values[k], "style", style.text());
        }
    }

    // setupViewPortForSVG
    let padding = num("diagramPadding").unwrap_or(8.0);
    dom.attr(Dom::ROOT, "class", "flowchart");
    let b = bounds.unwrap_or(Bounds {
        x0: 0.0,
        y0: 0.0,
        x1: 0.0,
        y1: 0.0,
    });
    let (bw, bh) = (b.x1 - b.x0 + padding * 2.0, b.y1 - b.y0 + padding * 2.0);
    doc::configure_size(&mut dom, js_num(bh), js_num(bw), use_max_width);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(b.x0 - padding),
            js_num(b.y0 - padding),
            js_num(bw),
            js_num(bh)
        ),
    );

    let treemap_vars = theme.get("treemap");
    let opt = |key: &str, default: &str| -> String {
        match treemap_vars.get(key) {
            v if !v.is_nullish() => v.to_js_string(),
            _ => default.to_string(),
        }
    };
    let diagram_css = fill_with(STYLES, &mut |expr| match expr {
        "labelColor" => opt("labelColor", &theme.s("textColor")),
        "valueColor" => opt("valueColor", &theme.s("textColor")),
        "titleColor" => opt("titleColor", &theme.s("titleColor")),
        e => {
            let key = e.strip_prefix("options.").unwrap_or(e);
            let default = match key {
                "sectionStrokeColor" | "leafStrokeColor" => "black",
                "sectionStrokeWidth" | "leafStrokeWidth" => "1",
                "sectionFillColor" | "leafFillColor" => "#efefef",
                "labelFontSize" => "12px",
                "valueFontSize" => "10px",
                "titleFontSize" => "14px",
                _ => "undefined",
            };
            opt(key, default)
        }
    });
    let mut user = user_styles(config);
    for (class, styles) in &chart.classes {
        if styles.is_empty() {
            continue;
        }
        let decls = class_declarations(styles);
        for element in ["> *", "span"] {
            user.push_str(&format!("\n.{class} {element} {{ {decls} }}"));
        }
    }
    let css = stylesheet(&style_options, &diagram_css, &user);
    doc::finish(
        dom,
        id,
        "treemap",
        chart.acc_title.as_deref(),
        chart.acc_description.as_deref(),
        css,
    )
}

/// The horizontal extent of a `text-anchor: middle` line centred on `cx`:
/// the chunk starts half its advance to the left, and the box spans the
/// glyphs' ink from there.
fn middle_extent(text: &str, size: f64, cx: f64) -> (f64, f64) {
    let (left, right, advance) = arial_bbox_metrics(text, size);
    // The chunk's origin is in layout units.
    let x = cx - advance / 2.0 + left;
    let x = (x * 64.0).round() / 64.0;
    (x, x + (right - left))
}

/// `cssImportantStyles` as the CSS object model serializes the rule's block.
fn class_declarations(styles: &[String]) -> String {
    let block = styles
        .iter()
        .map(|s| format!("{s} !important"))
        .collect::<Vec<_>>()
        .join(";");
    let mut style = InlineStyle::new(block);
    style.parsed();
    style.dirty = true;
    let decls = style.decls.as_mut().expect("parsed");
    // Values that could leave the rule are dropped, as the CSS parser would.
    for (k, v, _) in decls.iter_mut() {
        if k == "stroke-dasharray" {
            // The CSS object model writes dash lists comma separated.
            *v = v
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
        }
    }
    decls.retain(|(k, v, _)| {
        !k.contains(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            && !v.contains(['{', '}', '<', '>', '\\', ';'])
    });
    style.text()
}

pub(super) fn format_value(value: f64, format: &str) -> String {
    let (symbol, specifier) = match format.strip_prefix('$') {
        Some("0,0") => ("$", ",".to_owned()),
        Some(rest) if rest.contains(',') => {
            // Mermaid passes only the comma and optional precision to d3-format.
            let precision = rest.split_once('.').and_then(|(_, tail)| {
                let end = tail.bytes().take_while(u8::is_ascii_digit).count();
                let digits = &tail[..end];
                (!digits.is_empty()).then_some(digits)
            });
            (
                "$",
                precision.map_or_else(|| ",".into(), |p| format!(",.{p}")),
            )
        }
        Some(rest) => ("$", rest.into()),
        None => ("", format.into()),
    };
    let mut specifier = specifier.as_str();
    let grouped = specifier.starts_with(',');
    specifier = specifier.strip_prefix(',').unwrap_or(specifier);
    let precision = if let Some(rest) = specifier.strip_prefix('.') {
        let end = rest.bytes().take_while(u8::is_ascii_digit).count();
        specifier = &rest[end..];
        rest[..end].parse::<usize>().ok()
    } else {
        None
    };
    let trim = specifier.starts_with('~') || specifier.is_empty();
    specifier = specifier.strip_prefix('~').unwrap_or(specifier);
    let places = precision.unwrap_or(6).min(20);
    let significant = precision
        .unwrap_or(if specifier.is_empty() { 12 } else { 6 })
        .clamp(1, 21);
    let percent = matches!(specifier, "%" | "p");
    let value = if percent {
        (value * 100.0).min(f64::MAX)
    } else {
        value
    };
    let (mut number, unit) = match specifier {
        "e" => (exponent_notation(&format!("{value:.places$e}")), ""),
        "d" => (format!("{:.0}", value.round()), ""),
        "f" | "%" => (format!("{value:.places$}"), ""),
        "s" | "g" | "n" | "r" | "p" | "" => {
            let scientific = format!("{value:.p$e}", p = significant - 1);
            let (coefficient, exponent) = scientific.split_once('e').expect("scientific notation");
            let exponent: i32 = exponent.parse().expect("scientific exponent");
            if specifier == "s" {
                const PREFIXES: [&str; 17] = [
                    "y", "z", "a", "f", "p", "n", "µ", "m", "", "k", "M", "G", "T", "P", "E", "Z",
                    "Y",
                ];
                let prefix = exponent.div_euclid(3).clamp(-8, 8);
                let offset = exponent - 3 * prefix;
                (
                    decimal_notation(coefficient, offset),
                    PREFIXES[(prefix + 8) as usize],
                )
            } else if matches!(specifier, "r" | "p") || (-6..significant as i32).contains(&exponent)
            {
                (decimal_notation(coefficient, exponent), "")
            } else {
                (exponent_notation(&scientific), "")
            }
        }
        _ => return format_value(value, ","),
    };
    if trim {
        let end = number.find('e').unwrap_or(number.len());
        if number[..end].contains('.') {
            let trimmed = number[..end].trim_end_matches('0').trim_end_matches('.');
            number.replace_range(trimmed.len()..end, "");
        }
    }
    if (grouped || specifier == "n") && !number.contains('e') {
        let split = number.find('.').unwrap_or(number.len());
        for index in (1..split).rev().filter(|index| (split - index) % 3 == 0) {
            number.insert(index, ',');
        }
    }
    let suffix = if percent { "%" } else { unit };
    format!("{symbol}{number}{suffix}")
}

fn exponent_notation(scientific: &str) -> String {
    let (base, exponent) = scientific.split_once('e').expect("scientific notation");
    let plus = if exponent.starts_with('-') { "" } else { "+" };
    format!("{base}e{plus}{exponent}")
}

fn decimal_notation(coefficient: &str, exponent: i32) -> String {
    let mut digits = coefficient.replace('.', "");
    let point = exponent + 1;
    if point <= 0 {
        format!("0.{}{digits}", "0".repeat((-point) as usize))
    } else {
        let point = point as usize;
        if point < digits.len() {
            digits.insert(point, '.');
        } else {
            digits.push_str(&"0".repeat(point - digits.len()));
        }
        digits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorten_keeps_what_removing_one_unit_at_a_time_keeps() {
        let slow = |text: &str, available: f64| {
            let units: Vec<u16> = text.encode_utf16().collect();
            (0..units.len()).rev().find_map(|len| {
                let shown = String::from_utf16_lossy(&units[..len]) + "...";
                (text_length(&shown, 12.0, true) <= available).then_some(shown)
            })
        };
        for text in [
            "AVAVA To Wa. Yes, LT",
            "  leading  and   inner \t spaces  ",
            "emoji 😀😀 and 漢字 𠮷野家",
            "...",
            "é",
            "   ",
        ] {
            for available in 0..160 {
                let available = f64::from(available);
                assert_eq!(
                    shorten(text, available),
                    slow(text, available),
                    "{text:?} in {available}"
                );
            }
        }
    }
}
