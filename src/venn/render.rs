//! Mermaid 12.3's `vennRenderer.ts`, with the DOM that venn.js's
//! `VennDiagram` builds for it.

use super::layout::{intersection_area_path, solve, Area, Layout};
use super::{Region, TextNode, Venn};
use crate::color;
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, normalize_color, Dom, NodeId};
use crate::rough;
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::theme::{Theme, V};
use crate::RenderOptions;
use std::collections::BTreeMap;

const STYLES: &str = r#"
  .venn-title {
    font-size: 32px;
    fill: ${options.vennTitleTextColor};
    font-family: ${options.fontFamily};
  }

  .venn-circle text {
    font-size: 48px;
    font-family: ${options.fontFamily};
  }

  .venn-intersection text {
    font-size: 48px;
    fill: ${options.vennSetTextColor};
    font-family: ${options.fontFamily};
  }

  .venn-text-node {
    font-family: ${options.fontFamily};
    color: ${options.vennSetTextColor};
  }
"#;

/// d3's `schemeCategory10`, venn.js's default circle colours.
const CATEGORY10: [&str; 10] = [
    "#1f77b4", "#ff7f0e", "#2ca02c", "#d62728", "#9467bd", "#8c564b", "#e377c2", "#7f7f7f",
    "#bcbd22", "#17becf",
];

/// Renders a Venn diagram to a standalone SVG, as Mermaid 12.3 does.
pub fn render(diagram: &Venn, options: &RenderOptions) -> String {
    let cfg = &diagram.config;
    let theme = Theme::resolve(cfg, "venn");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let look = cfg.look.as_deref().unwrap_or("classic");
    let style_options = StyleOptions {
        theme: &theme,
        look,
        svg_id: &svg_id,
    };
    let diagram_css = fill(STYLES, &style_options, &mut |e| panic!("venn style {e}"));
    let css = stylesheet(&style_options, &diagram_css, &user_styles(cfg));

    let setting = |name: &str| cfg.lookup("venn", name);
    let number =
        |name: &str, default: f64| setting(name).and_then(Value::as_f64).unwrap_or(default);
    let flag =
        |name: &str, default: bool| setting(name).and_then(Value::as_bool).unwrap_or(default);
    let truthy = |v: V| v.truthy().then(|| v.to_js_string());
    let defined = |v: V| (!v.is_nullish()).then(|| v.to_js_string());

    let theme_colors: Vec<String> = (1..=8)
        .filter_map(|i| truthy(theme.get(&format!("venn{i}"))))
        .collect();
    let title = diagram.title.as_deref().filter(|t| !t.is_empty());
    let style_by_key = &diagram.styles;
    let render_sets = ensure_pairwise_subsets(&diagram.regions);

    let svg_width = number("width", 800.0);
    let svg_height = number("height", 450.0);
    let scale = svg_width / 1600.0;
    let title_height = if title.is_some() { 48.0 * scale } else { 0.0 };
    let default_text_color = defined(theme.get("primaryTextColor"))
        .or_else(|| defined(theme.get("textColor")))
        .unwrap_or_default();

    let mut dom = doc::root(id);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("0 0 {} {}", js_num(svg_width), js_num(svg_height)),
    );
    if let Some(title) = title {
        let t = dom.append(Dom::ROOT, "text");
        dom.text(t, title.to_string());
        dom.attr(t, "class", "venn-title")
            .attr(t, "font-size", format!("{}px", js_num(32.0 * scale)))
            .attr(t, "text-anchor", "middle")
            .attr(t, "dominant-baseline", "middle")
            .attr(t, "x", "50%")
            .num(t, "y", 32.0 * scale);
        let color =
            truthy(theme.get("vennTitleTextColor")).unwrap_or_else(|| theme.s("titleColor"));
        set_color(&mut dom, t, "fill", &color);
    }

    // venn.js's `VennDiagram`, drawn in a detached `<svg>`.
    let width = svg_width;
    let height = svg_height - title_height;
    let to_remove: Vec<&String> = render_sets
        .iter()
        .filter(|d| d.size == 0.0 && d.sets.len() == 1)
        .map(|d| &d.sets[0])
        .collect();
    let data: Vec<&Region> = render_sets
        .iter()
        .filter(|d| !d.sets.iter().any(|s| to_remove.contains(&s)))
        .collect();
    let chart = solve(&areas(data.iter().copied()), width, height, 15.0);
    let mut labels: Vec<(String, String)> = Vec::new();
    for d in &data {
        if let Some(label) = d.label.as_deref().filter(|l| !l.is_empty()) {
            let key = d.sets.join(",");
            match labels.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = label.to_string(),
                None => labels.push((key, label.to_string())),
            }
        }
    }
    let label = |sets: &[String]| -> String {
        let key = sets.join(",");
        if let Some((_, l)) = labels.iter().find(|(k, _)| *k == key) {
            return l.clone();
        }
        if sets.len() == 1 {
            return sets[0].clone();
        }
        String::new()
    };

    let group = dom.append(Dom::ROOT, "g");
    dom.attr(
        group,
        "transform",
        format!("translate(0, {})", js_num(title_height)),
    );
    let mut colour_keys: Vec<String> = Vec::new();
    let mut colour = |sets: &[String]| {
        let key = sets.join(",");
        let i = match colour_keys.iter().position(|k| *k == key) {
            Some(i) => i,
            None => {
                colour_keys.push(key);
                colour_keys.len() - 1
            }
        };
        CATEGORY10[i % CATEGORY10.len()]
    };
    let mut areas_dom: Vec<(&Region, NodeId, NodeId, NodeId)> = Vec::new();
    for d in &data {
        let circle = d.sets.len() == 1;
        let g = dom.append(group, "g");
        dom.attr(
            g,
            "class",
            if circle {
                "venn-area venn-circle"
            } else {
                "venn-area venn-intersection"
            },
        )
        .attr(g, "data-venn-sets", d.sets.join("_"));
        let path = dom.append(g, "path");
        let text = dom.append(g, "text");
        dom.attr(text, "class", "label")
            .attr(text, "text-anchor", "middle")
            .attr(text, "dy", ".35em")
            .num(text, "x", width / 2.0)
            .num(text, "y", height / 2.0);
        dom.style_raw(path, "fill-opacity", "0".into());
        if circle {
            let c = colour(&d.sets);
            dom.style(path, "fill", c);
            dom.style_raw(path, "fill-opacity", "0.25".into());
        }
        let text_fill = if circle { colour(&d.sets) } else { "#444" };
        dom.style(text, "fill", text_fill);
        areas_dom.push((d, g, path, text));
    }
    let mut chart_paths: Vec<String> = Vec::with_capacity(areas_dom.len());
    for &(d, _, path, text) in &areas_dom {
        let d_attr = chart
            .circles_of(&d.sets)
            .map(|c| intersection_area_path(&c))
            .unwrap_or_else(|| "M 0 0".into());
        let d_attr = d_attr.trim().to_string();
        chart_paths.push(d_attr.clone());
        dom.attr(path, "d", d_attr);
        if let Some(centre) = chart.text_centre(&d.sets) {
            dom.num(text, "x", centre.x.floor())
                .num(text, "y", centre.y.floor());
            wrap_text(
                &mut dom,
                text,
                &label(&d.sets),
                centre.x.floor(),
                centre.y.floor(),
            );
        }
    }

    let hand_drawn = look == "handDrawn";
    // `venn.layout`, for the text nodes and the hand-drawn circles.
    let layout = (hand_drawn || !diagram.text_nodes.is_empty()).then(|| {
        solve(
            &areas(render_sets.iter()),
            svg_width,
            svg_height - title_height,
            number("padding", 8.0),
        )
    });
    if let Some(layout) = layout.as_ref().filter(|_| !diagram.text_nodes.is_empty()) {
        render_text_nodes(
            &mut dom,
            group,
            &render_sets,
            layout,
            &diagram.text_nodes,
            scale,
            style_by_key,
            flag("useDebugLayout", false),
        );
    }

    // Colors of the set circles.
    let theme_dark = {
        let bg = truthy(theme.get("background")).unwrap_or_else(|| "#f4f4f4".into());
        color::is_dark(&bg)
    };
    let primary = theme.s("primaryColor");
    let mut i = 0;
    for &(d, g, path, text) in &areas_dom {
        let style = style_by_key.get(&d.sets);
        let custom = |name: &str| style.and_then(|s| s.get(name)).map(String::as_str);
        if d.sets.len() == 1 {
            let palette =
                (!theme_colors.is_empty()).then(|| theme_colors[i % theme_colors.len()].clone());
            let base = custom("fill")
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .or(palette)
                .unwrap_or_else(|| primary.clone());
            dom.attr(
                g,
                "class",
                format!("venn-area venn-circle venn-set-{}", i % 8),
            );
            let fill_opacity = custom("fill-opacity");
            let stroke = custom("stroke")
                .filter(|v| !v.is_empty())
                .unwrap_or(&base)
                .to_string();
            let stroke_width = custom("stroke-width")
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| js_num(5.0 * scale));
            if hand_drawn {
                let circle = layout
                    .as_ref()
                    .and_then(|l| l.circles_of(&d.sets))
                    .and_then(|c| c.first().copied());
                if let Some(c) = circle {
                    let mut options = rough::Options::default();
                    options.roughness = 0.7;
                    options.seed = cfg.hand_drawn_seed();
                    options.fill = true;
                    options.fill_style = rough::FillStyle::Hachure;
                    options.fill_weight = 2.0;
                    options.hachure_gap = 8.0;
                    options.hachure_angle = -41.0 + i as f64 * 60.0;
                    options.stroke_width = parse_float(&stroke_width);
                    let fill = color::adjust_channels(&base, &[('a', -0.7)]);
                    let shape = rough::circle(c.x, c.y, c.radius * 2.0, &options);
                    dom.replace_raw(path, rough_svg(&shape, &options, &stroke, &fill));
                }
            } else {
                set_color(&mut dom, path, "fill", &base);
                match fill_opacity {
                    Some(v) => set_number(&mut dom, path, "fill-opacity", v),
                    None => {
                        dom.style_raw(path, "fill-opacity", "0.1".into());
                    }
                }
                set_color(&mut dom, path, "stroke", &stroke);
                set_number(&mut dom, path, "stroke-width", &stroke_width);
                dom.style_raw(path, "stroke-opacity", "0.95".into());
            }
            let text_color = custom("color")
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    if theme_dark {
                        color::lighten(&base, 30.0)
                    } else {
                        color::darken(&base, 30.0)
                    }
                });
            dom.style_raw(text, "font-size", format!("{}px", js_num(48.0 * scale)));
            set_color(&mut dom, text, "fill", &text_color);
            i += 1;
        }
    }
    for &(d, _, _, text) in &areas_dom {
        if d.sets.len() == 1 {
            continue;
        }
        let style = style_by_key.get(&d.sets);
        let custom = |name: &str| style.and_then(|s| s.get(name)).map(String::as_str);
        dom.style_raw(text, "font-size", format!("{}px", js_num(48.0 * scale)));
        let text_fill = custom("color")
            .map(str::to_string)
            .or_else(|| defined(theme.get("vennSetTextColor")))
            .unwrap_or_else(|| default_text_color.clone());
        set_color(&mut dom, text, "fill", &text_fill);
    }
    for (k, &(d, _, path, _)) in areas_dom.iter().enumerate() {
        if d.sets.len() == 1 {
            continue;
        }
        let fill = style_by_key.get(&d.sets).and_then(|s| s.get("fill"));
        if hand_drawn {
            match fill.filter(|f| !f.is_empty()) {
                Some(fill) => {
                    let mut options = rough::Options::default();
                    options.roughness = 0.7;
                    options.seed = cfg.hand_drawn_seed();
                    options.fill = true;
                    options.fill_style = rough::FillStyle::CrossHatch;
                    options.fill_weight = 2.0;
                    options.hachure_gap = 6.0;
                    options.hachure_angle = 60.0;
                    options.stroke = false;
                    let fill = color::adjust_channels(fill, &[('a', -0.3)]);
                    let shape = rough::path(&chart_paths[k], &options);
                    dom.replace_raw(path, rough_svg(&shape, &options, "none", &fill));
                }
                None => {
                    dom.style_raw(path, "fill-opacity", "0".into());
                }
            }
            continue;
        }
        let opacity = if fill.is_some_and(|f| !f.is_empty()) {
            "1"
        } else {
            "0"
        };
        dom.style_raw(path, "fill-opacity", opacity.into());
        set_color(
            &mut dom,
            path,
            "fill",
            fill.map_or("transparent", String::as_str),
        );
    }

    doc::configure_size(
        &mut dom,
        js_num(svg_height),
        js_num(svg_width),
        flag("useMaxWidth", true),
    );
    doc::finish(dom, id, "venn", None, None, css)
}

/// rough.js's `RoughSVG.draw`: the shape as a `<g>` of paths.
fn rough_svg(shape: &rough::Drawable, o: &rough::Options, stroke: &str, fill: &str) -> String {
    let mut out = String::from("<g>");
    let mut push = |d: &str, stroke: &str, width: f64, fill: &str| {
        out.push_str("<path d=\"");
        out.push_str(d);
        out.push_str("\" stroke=\"");
        crate::dom::escape_attr(stroke, &mut out);
        out.push_str("\" stroke-width=\"");
        out.push_str(&js_num(width));
        out.push_str("\" fill=\"");
        crate::dom::escape_attr(fill, &mut out);
        out.push_str("\"></path>");
    };
    for set in &shape.sets {
        match set.kind {
            rough::SetKind::Path => push(set.d(), stroke, o.stroke_width, "none"),
            rough::SetKind::FillPath => push(set.d(), "none", 0.0, fill),
            rough::SetKind::FillSketch => {
                let weight = if o.fill_weight < 0.0 {
                    o.stroke_width / 2.0
                } else {
                    o.fill_weight
                };
                push(set.d(), fill, weight, "none");
            }
        }
    }
    out.push_str("</g>");
    out
}

/// JavaScript's `parseFloat`.
fn parse_float(s: &str) -> f64 {
    let s = s.trim_start();
    let b = s.as_bytes();
    let mut end = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        end = 1;
    }
    let mut dot = false;
    let mut digits = false;
    while end < b.len() {
        match b[end] {
            b'0'..=b'9' => digits = true,
            b'.' if !dot => dot = true,
            _ => break,
        }
        end += 1;
    }
    if !digits {
        return f64::NAN;
    }
    s[..end].trim_end_matches('.').parse().unwrap_or(f64::NAN)
}

fn areas<'a>(regions: impl Iterator<Item = &'a Region>) -> Vec<Area> {
    regions
        .map(|r| Area {
            sets: r.sets.clone(),
            size: r.size,
        })
        .collect()
}

/// Sets a color style as the browser's CSSOM stores it, or leaves the
/// property as it was when the value is not a color (the browser ignores
/// invalid values).
fn set_color(dom: &mut Dom, node: NodeId, name: &'static str, value: &str) {
    let v = value.trim();
    let lower = v.to_ascii_lowercase();
    if matches!(lower.as_str(), "transparent" | "currentcolor" | "none")
        || (!lower.is_empty()
            && lower.bytes().all(|b| b.is_ascii_lowercase())
            && color::css_rgba(&lower).is_some())
    {
        dom.style_raw(node, name, lower);
    } else if let Some(c) = normalize_color(v) {
        dom.style_raw(node, name, c);
    }
}

/// Sets a numeric style (`fill-opacity`, `stroke-width`) as the browser
/// serializes it, or leaves the property as it was for an invalid value.
fn set_number(dom: &mut Dom, node: NodeId, name: &'static str, value: &str) {
    let v = value.trim();
    let (num, unit) = match v.find(|c: char| c.is_ascii_alphabetic() || c == '%') {
        Some(i) => (&v[..i], &v[i..]),
        None => (v, ""),
    };
    let unit_ok = match unit {
        "" => true,
        "%" => true,
        u => {
            name == "stroke-width"
                && matches!(
                    u,
                    "px" | "em" | "rem" | "pt" | "ex" | "cm" | "mm" | "in" | "pc"
                )
        }
    };
    let parsed = num
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0 && !num.contains(['e', 'E']));
    if let (Some(n), true) = (parsed, unit_ok) {
        dom.style_raw(
            node,
            name,
            format!("{}{}", js_num(n), unit.to_ascii_lowercase()),
        );
    }
}

/// venn.js's `wrapText`. In Mermaid the text is measured while detached
/// from the document, so `getComputedTextLength()` is 0 and lines never
/// wrap: the words are joined by single spaces into one `<tspan>`, up to the
/// first empty word.
fn wrap_text(dom: &mut Dom, text: NodeId, label: &str, x: f64, y: f64) {
    let words: Vec<&str> = js_split_whitespace(label);
    let mut iter = words.into_iter();
    let first = iter.next().unwrap_or("");
    let mut line = vec![first];
    for word in iter {
        if word.is_empty() {
            break;
        }
        line.push(word);
    }
    dom.text(text, String::new());
    let tspan = dom.append(text, "tspan");
    dom.text(tspan, line.join(" "));
    dom.num(tspan, "x", x)
        .num(tspan, "y", y)
        .attr(tspan, "dy", "0.35em");
}

/// `label.split(/\s+/)`.
fn js_split_whitespace(s: &str) -> Vec<&str> {
    let is_space = |c: char| {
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
    };
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_space = false;
    for (i, c) in s.char_indices() {
        if is_space(c) {
            if !in_space {
                out.push(&s[start..i]);
                in_space = true;
            }
        } else if in_space {
            start = i;
            in_space = false;
        }
    }
    out.push(if in_space { "" } else { &s[start..] });
    out
}

#[allow(clippy::too_many_arguments)]
fn render_text_nodes(
    dom: &mut Dom,
    group: NodeId,
    render_sets: &[Region],
    layout: &Layout,
    text_nodes: &[TextNode],
    scale: f64,
    style_by_key: &BTreeMap<Vec<String>, BTreeMap<String, String>>,
    debug: bool,
) {
    let text_group = dom.append(group, "g");
    dom.attr(text_group, "class", "venn-text-nodes");
    let mut by_area: Vec<(&Vec<String>, Vec<&TextNode>)> = Vec::new();
    for node in text_nodes {
        match by_area.iter_mut().find(|(k, _)| **k == node.sets) {
            Some(slot) => slot.1.push(node),
            None => by_area.push((&node.sets, vec![node])),
        }
    }
    for (key, nodes) in by_area {
        // `layoutByKey`: the last area with these sets wins.
        let Some(area) = render_sets.iter().rev().find(|r| r.sets == *key) else {
            continue;
        };
        let Some(centre) = layout.text_centre(&area.sets) else {
            continue;
        };
        let circles = layout.circles_of(&area.sets).unwrap_or_default();
        let (cx, cy) = (centre.x, centre.y);
        let min_circle_radius = circles
            .iter()
            .fold(f64::INFINITY, |m, c| js_min(m, c.radius));
        let inner_raw = circles.iter().fold(f64::INFINITY, |m, c| {
            js_min(m, c.radius - crate::jsmath::hypot(cx - c.x, cy - c.y))
        });
        let mut inner = if inner_raw.is_finite() {
            js_max(0.0, inner_raw)
        } else {
            0.0
        };
        if inner == 0.0 && min_circle_radius.is_finite() {
            inner = min_circle_radius * 0.6;
        }
        let area_group = dom.append(text_group, "g");
        dom.attr(area_group, "class", "venn-text-area").attr(
            area_group,
            "font-size",
            format!("{}px", js_num(40.0 * scale)),
        );
        if debug {
            let c = dom.append(area_group, "circle");
            dom.attr(c, "class", "venn-text-debug-circle")
                .num(c, "cx", cx)
                .num(c, "cy", cy)
                .num(c, "r", inner)
                .attr(c, "fill", "none")
                .attr(c, "stroke", "purple")
                .num(c, "stroke-width", 1.5 * scale)
                .attr(
                    c,
                    "stroke-dasharray",
                    format!("{} {}", js_num(6.0 * scale), js_num(4.0 * scale)),
                );
        }
        let inner_width = js_max(80.0 * scale, inner * 2.0 * 0.95);
        let inner_height = js_max(60.0 * scale, inner * 2.0 * 0.95);
        let has_label = area.label.as_deref().is_some_and(|l| !l.is_empty());
        let label_offset_base = if has_label {
            js_min(32.0 * scale, inner * 0.25)
        } else {
            0.0
        };
        let label_offset = label_offset_base + if nodes.len() <= 2 { 30.0 * scale } else { 0.0 };
        let start_x = cx - inner_width / 2.0;
        let start_y = cy - inner_height / 2.0 + label_offset;
        let cols = ((nodes.len() as f64).sqrt().ceil() as usize).max(1);
        let rows = nodes.len().div_ceil(cols).max(1);
        let cell_width = inner_width / cols as f64;
        let cell_height = inner_height / rows as f64;
        for (i, node) in nodes.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let x = start_x + cell_width * (col as f64 + 0.5);
            let y = start_y + cell_height * (row as f64 + 0.5);
            if debug {
                let r = dom.append(area_group, "rect");
                dom.attr(r, "class", "venn-text-debug-cell")
                    .num(r, "x", start_x + cell_width * col as f64)
                    .num(r, "y", start_y + cell_height * row as f64)
                    .num(r, "width", cell_width)
                    .num(r, "height", cell_height)
                    .attr(r, "fill", "none")
                    .attr(r, "stroke", "teal")
                    .num(r, "stroke-width", 1.0 * scale)
                    .attr(
                        r,
                        "stroke-dasharray",
                        format!("{} {}", js_num(4.0 * scale), js_num(3.0 * scale)),
                    );
            }
            let box_width = cell_width * 0.9;
            let box_height = cell_height * 0.9;
            let fo = dom.append(area_group, "foreignObject");
            dom.attr(fo, "class", "venn-text-node-fo")
                .num(fo, "width", box_width)
                .num(fo, "height", box_height)
                .num(fo, "x", x - box_width / 2.0)
                .num(fo, "y", y - box_height / 2.0)
                .attr(fo, "overflow", "visible");
            let span = dom.append(fo, "span");
            dom.attr(span, "class", "venn-text-node").attr(
                span,
                "xmlns",
                "http://www.w3.org/1999/xhtml",
            );
            for (k, v) in [
                ("display", "flex"),
                ("width", "100%"),
                ("height", "100%"),
                ("white-space", "normal"),
                ("align-items", "center"),
                ("justify-content", "center"),
                ("text-align", "center"),
                ("overflow-wrap", "normal"),
                ("word-break", "normal"),
            ] {
                dom.style_raw(span, k, v.to_string());
            }
            dom.text(span, node.label.clone().unwrap_or_else(|| node.id.clone()));
            let color = style_by_key
                .get(std::slice::from_ref(&node.id))
                .and_then(|s| s.get("color"))
                .filter(|c| !c.is_empty());
            if let Some(color) = color {
                set_color(dom, span, "color", color);
            }
        }
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `ensurePairwiseSubsets`: every pair of sets of an N-set union (N >= 3)
/// gets a region for the layout when none is declared.
fn ensure_pairwise_subsets(subsets: &[Region]) -> Vec<Region> {
    let mut existing: Vec<String> = subsets
        .iter()
        .map(|s| {
            let mut sets = s.sets.clone();
            js_sort(&mut sets);
            sets.join("|")
        })
        .collect();
    let mut sizes: Vec<(&String, f64)> = Vec::new();
    for s in subsets.iter().filter(|s| s.sets.len() == 1) {
        match sizes.iter_mut().find(|(k, _)| **k == s.sets[0]) {
            Some(slot) => slot.1 = s.size,
            None => sizes.push((&s.sets[0], s.size)),
        }
    }
    let size_of = |k: &String| sizes.iter().find(|(s, _)| *s == k).map(|(_, v)| *v);
    let mut synthetic = Vec::new();
    for subset in subsets.iter().filter(|s| s.sets.len() >= 3) {
        let mut members = subset.sets.clone();
        js_sort(&mut members);
        for i in 0..members.len().saturating_sub(1) {
            for j in i + 1..members.len() {
                let pair = vec![members[i].clone(), members[j].clone()];
                let key = pair.join("|");
                if !existing.contains(&key) {
                    existing.push(key);
                    let size = match (size_of(&pair[0]), size_of(&pair[1])) {
                        (Some(a), Some(b)) => js_min(a, b) / 4.0,
                        _ => 2.5,
                    };
                    synthetic.push(Region {
                        sets: pair,
                        size,
                        label: Some(String::new()),
                    });
                }
            }
        }
    }
    let mut out = subsets.to_vec();
    out.extend(synthetic);
    out
}

/// `Array.prototype.sort()` on strings: UTF-16 code unit order.
pub(super) fn js_sort(v: &mut [String]) {
    v.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
}
