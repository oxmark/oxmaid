use crate::browser_math::{BrowserMath, BrowserMath32};
use std::collections::BTreeMap;
use std::fmt::Write;

use super::{Cardinality, Er};
use crate::c4::label::Rect32;
use crate::color;
use crate::config::Value;
use crate::doc;
use crate::dom::{escape_attr, escape_text, js_num, normalize_color, Dom};
use crate::elk::mermaid::line_jump::{rewrite_dasharray_style, RenderedEdgePath};
use crate::elk::mermaid::{self, line_hops::apply_elk_line_jumps};
use crate::elk::{self, base64, points_json, Rect};
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::layered::mermaid as layered_mermaid;
use crate::layered::route_path::RoutedEdge;
use crate::layout::Point;
use crate::rough;
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::svg::safe_css_value;
use crate::text::svg_label::{self, Word};
use crate::text::{
    arial_bbox_width, arial_width, layout_units, svg_text_height, svg_text_width, FontStyle,
    SvgFont,
};
use crate::theme::{Theme as ThemeVars, V};
use crate::RenderOptions;

#[derive(Clone, Default)]
struct Label {
    html: String,
    width: f64,
    height: f64,
    /// Text runs of each line, for wrapping.
    runs: Vec<Vec<(String, FontStyle)>>,
    size: f64,
    /// Laid out in a fixed-width `display: table` box.
    wrapped: bool,
    /// Plain text in the div, without the `nodeLabel` span.
    bare: bool,
    /// With `htmlLabels: false`, the SVG text lines and their `getBBox()`.
    svg: Option<(Vec<Vec<Word>>, Rect32)>,
    /// The SVG text's first row was flattened to one text node.
    flat: bool,
}

impl Label {
    fn new(raw: &str, size: f64) -> Self {
        let text = break_tags(raw);
        if text.trim().is_empty() {
            return Self::default();
        }
        let mut lines = vec![(String::new(), Vec::new())];
        let mut segs = parse_markdown(&text);
        // `***a***` is emphasis around strong text, as CommonMark matches
        // the closing run's inner delimiters first.
        let t = text.trim();
        if segs.len() >= 4 && (t.starts_with("***") || t.starts_with("___")) {
            let n = segs.len();
            let is = |s: &Seg, tag: &str| matches!(s, Seg::Tag(t) if t == tag);
            if is(&segs[0], "<strong>")
                && is(&segs[1], "<em>")
                && is(&segs[n - 2], "</em>")
                && is(&segs[n - 1], "</strong>")
            {
                segs.swap(0, 1);
                segs.swap(n - 2, n - 1);
            }
        }
        for seg in segs {
            let line = lines.last_mut().expect("at least one line");
            match seg {
                Seg::Break => lines.push((String::new(), Vec::new())),
                Seg::Text(s, style) => {
                    escape_text(&s, &mut line.0);
                    line.1.push((s, style));
                }
                Seg::Tag(t) => line.0.push_str(&t),
            }
        }
        let width = lines
            .iter()
            .map(|l| {
                // Chromium rounds each text node up to its layout unit.
                l.1.iter()
                    .map(|(t, st)| layout_units(arial_width(t, size, *st)))
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        let html: Vec<_> = lines.iter().map(|l| l.0.as_str()).collect();
        Self {
            html: format!("<p>{}</p>", html.join("<br>")),
            width,
            height: lines.len() as f64 * size * 1.5,
            runs: lines.into_iter().map(|l| l.1).collect(),
            size,
            wrapped: false,
            bare: false,
            svg: None,
            flat: false,
        }
    }

    /// A label set as SVG text (`createText` with `useHtmlLabels` off),
    /// wrapped at `wrap`; `background` sizes it with its padded background.
    fn svg(raw: &str, size: f64, wrap: f64, markdown: bool, background: bool) -> Self {
        let (lines, bbox) = svg_label::layout(raw, markdown, wrap, size, false, background);
        let (width, height) = if background && !raw.is_empty() {
            svg_label::background_size(&bbox)
        } else {
            (bbox.w, bbox.h)
        };
        Self {
            width,
            height,
            size,
            svg: Some((lines, bbox)),
            ..Self::default()
        }
    }

    /// Lays the label out in a `max-width` box: when it does not fit, the
    /// box gets that width and the text breaks after spaces and hyphens.
    fn fit(&mut self, max: f64) {
        // `createText` lays a label that reaches the width out in a table.
        if self.width < max {
            return;
        }
        self.wrapped = true;
        let mut widest = max;
        let mut rows = 0;
        for line in &self.runs {
            // Unbreakable chunks: (width without trailing space, with it).
            let mut chunks: Vec<(f64, f64)> = Vec::new();
            let mut current = String::new();
            let mut style = FontStyle::Regular;
            let mut acc = 0.0;
            let flush = |current: &mut String,
                         acc: &mut f64,
                         style: FontStyle,
                         chunks: &mut Vec<(f64, f64)>,
                         end: bool| {
                let full = *acc + arial_width(current, self.size, style);
                let trimmed = *acc + arial_width(current.trim_end(), self.size, style);
                if end {
                    chunks.push((trimmed, full));
                    *acc = 0.0;
                } else {
                    *acc = full;
                }
                current.clear();
            };
            for (t, st) in line {
                if !current.is_empty() {
                    flush(&mut current, &mut acc, style, &mut chunks, false);
                }
                style = *st;
                let mut chars = t.chars().peekable();
                while let Some(c) = chars.next() {
                    current.push(c);
                    let next = chars.peek().copied();
                    let breaks = (c == ' ' && next != Some(' '))
                        || (c == '-' && next.is_some_and(char::is_alphanumeric));
                    if breaks {
                        flush(&mut current, &mut acc, style, &mut chunks, true);
                    }
                }
            }
            if !current.is_empty() || acc > 0.0 {
                flush(&mut current, &mut acc, style, &mut chunks, true);
            }
            let mut used = 0.0;
            let mut line_rows = 1;
            for (k, (trimmed, full)) in chunks.iter().enumerate() {
                widest = widest.max(layout_units(*trimmed));
                if k > 0 && used + trimmed > max + 1e-9 {
                    line_rows += 1;
                    used = 0.0;
                }
                used += full;
            }
            rows += line_rows;
        }
        self.width = widest;
        self.height = rows as f64 * self.size * 1.5;
    }

    fn html(&self) -> String {
        self.html.clone()
    }
}

fn break_tags(text: &str) -> String {
    let mut out = String::new();
    let mut tail = text;
    while let Some((before, after)) = tail.split_once('<') {
        out.push_str(before);
        let br = after.find('>').filter(|&end| {
            after[..end]
                .trim()
                .trim_matches('/')
                .trim()
                .eq_ignore_ascii_case("br")
        });
        if let Some(index) = br {
            out.push('\n');
            tail = &after[index + 1..];
        } else {
            out.push('<');
            tail = after;
        }
    }
    out.push_str(tail);
    out
}

/// Mermaid's `parseGenericTypes`: `List~int~` gives `List<int>`.
fn generic(input: &str) -> String {
    // `split(/(,)/)` keeps the commas as their own items.
    let mut sets: Vec<&str> = Vec::new();
    for (i, part) in input.split(',').enumerate() {
        if i > 0 {
            sets.push(",");
        }
        sets.push(part);
    }
    let mut out = String::with_capacity(input.len());
    let mut last_len = 0;
    let mut i = 0;
    while i < sets.len() {
        let mut this = std::borrow::Cow::Borrowed(sets[i]);
        if this == "," && i > 0 && i + 1 < sets.len() {
            let (prev, next) = (sets[i - 1], sets[i + 1]);
            if prev.matches('~').count() == 1 && next.matches('~').count() == 1 {
                this = format!("{prev},{next}").into();
                i += 1;
                out.truncate(out.len() - last_len);
            }
        }
        let start = out.len();
        process_generic_set(&this, &mut out);
        last_len = out.len() - start;
        i += 1;
    }
    out
}

/// `processSet`: pairs the outermost tildes into brackets, inwards.
fn process_generic_set(input: &str, out: &mut String) {
    let tildes = input.matches('~').count();
    if tildes <= 1 {
        out.push_str(input);
        return;
    }
    let mut s = input;
    if tildes % 2 != 0 && s.starts_with('~') {
        s = &s[1..];
        out.push('~');
    }
    let mut chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    loop {
        let first = chars[lo..hi].iter().position(|&c| c == '~').map(|p| p + lo);
        let last = chars[lo..hi]
            .iter()
            .rposition(|&c| c == '~')
            .map(|p| p + lo);
        match (first, last) {
            (Some(f), Some(l)) if f != l => {
                chars[f] = '<';
                chars[l] = '>';
                (lo, hi) = (f + 1, l);
            }
            _ => break,
        }
    }
    out.extend(chars);
}

struct EntityBox {
    source_index: usize,
    name: Label,
    name_text: String,
    columns: [f64; 4],
    rows: Vec<([Label; 4], f64)>,
    raw_rows: Vec<[String; 4]>,
    header_height: f64,
    label_padding: f64,
    text_padding: f64,
    min_width_applied: bool,
    width: f64,
    height: f64,
    /// How far an empty SVG cell of a missing column sticks out on the
    /// right: `getBBox()` counts its empty `<text>`.
    overhang: f64,
}

impl EntityBox {
    #[allow(clippy::too_many_arguments)]
    fn new(
        chart: &Er,
        i: usize,
        font_size: f64,
        pad: f64,
        text_pad: f64,
        (min_width, min_height): (f64, f64),
        node_html: bool,
        own_styles: Option<&[String]>,
    ) -> Self {
        let entity = &chart.entities[i];
        let own = own_styles.unwrap_or(&entity.styles);
        let styles = ordered_styles(&entity.classes, own, &chart.class_defs);
        let size = styles
            .iter()
            .find(|(k, _)| k == "font-size")
            .and_then(|(_, s)| s.trim_end_matches("px").parse::<f64>().ok())
            .filter(|size| size.is_finite() && *size >= 0.0)
            .unwrap_or(font_size);
        let bold = styles
            .iter()
            .any(|(k, v)| k == "font-weight" && (v == "bold" || v == "700"));
        let name_text = entity
            .alias
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&entity.name)
            .to_string();
        let mut name = Label::new(&name_text, size);
        if bold {
            for run in name.runs.iter_mut().flatten() {
                run.1 = FontStyle::Bold;
            }
            name.width = name
                .runs
                .iter()
                .map(|l| {
                    l.iter()
                        .map(|(t, st)| layout_units(arial_width(t, size, *st)))
                        .sum()
                })
                .fold(0.0, f64::max);
        }
        if !node_html && !entity.attributes.is_empty() {
            name = svg_cell(&name_text, size);
        }
        let mut columns = [pad; 4];
        let mut have = [true, true, false, false];
        let mut rows = Vec::new();
        let mut raw_rows = Vec::new();
        for attr in &entity.attributes {
            have[2] |= !attr.keys.is_empty();
            have[3] |= attr.comment.as_ref().is_some_and(|s| !s.is_empty());
            let raw = [
                generic(&attr.data_type),
                generic(&attr.name),
                attr.keys.join(","),
                attr.comment.clone().unwrap_or_default(),
            ];
            // Mermaid escapes generic types (`type~T~`) as `type&lt;T&gt;`,
            // sizes the box for that text and then sets the div's
            // `textContent` back to `type<T>`, which drops its span.
            let mut raw = raw;
            let row = if node_html {
                let mut data_type = Label::new(&raw[0], size);
                if raw[0] != attr.data_type {
                    // The div's `textContent`: the rendered text, without
                    // its markup.
                    let text: String = data_type
                        .runs
                        .iter()
                        .flatten()
                        .map(|(t, _)| t.as_str())
                        .collect();
                    data_type.html = esc_text(&text);
                    data_type.bare = true;
                    // `addText` measures the div after that: one plain run.
                    data_type.width = layout_units(arial_width(&text, size, FontStyle::Regular));
                    data_type.height = size * 1.5;
                }
                if data_type.bare {
                    raw[0] = raw[0].replace('<', "&lt;").replace('>', "&gt;");
                }
                [
                    data_type,
                    Label::new(&raw[1], size),
                    Label::new(&raw[2], size),
                    Label::new(&raw[3], size),
                ]
            } else {
                [
                    attr.data_type.clone(),
                    attr.name.clone(),
                    raw[2].clone(),
                    raw[3].clone(),
                ]
                .map(|t| svg_cell(&t, size))
            };
            for (i, label) in row.iter().enumerate() {
                columns[i] = columns[i].max(label.width + pad);
            }
            let height = row.iter().map(|label| label.height).fold(0.0, f64::max) + text_pad;
            rows.push((row, height));
            raw_rows.push(raw);
        }
        for (col, is_used) in columns.iter_mut().zip(have) {
            if !is_used {
                *col = 0.0;
            }
        }
        let total_columns: f64 = columns.iter().sum();
        let extra = (name.width + 2.0 * pad - total_columns).max(0.0)
            / have.iter().filter(|&&is_used| is_used).count() as f64;
        for (col, is_used) in columns.iter_mut().zip(have) {
            if is_used {
                *col += extra;
            }
        }
        // `nameBBox.height += TEXT_PADDING` writes to the `SVGRect` of
        // `getBBox()`, which stores single precision.
        let header_height = if name.svg.is_some() {
            f64::from((name.height + text_pad) as f32)
        } else {
            name.height + text_pad
        };
        // Mermaid compares the name measured by `calculateTextWidth` (at
        // `config.fontSize`, not the label's size) with the minimum width.
        let min_width_applied =
            rows.is_empty() && calculate_text_width(&name_text, 16.0) + 2.0 * pad < min_width;
        if rows.is_empty() {
            let wrap = if min_width_applied { min_width } else { 120.0 };
            if node_html {
                name.fit(wrap);
            } else {
                name = Label::svg(&name_text, size, wrap, true, false);
            }
        }
        let (width, height) = if rows.is_empty() {
            (
                if min_width_applied {
                    (name.width + 2.0 * pad).max(min_width)
                } else {
                    name.width + 2.0 * pad
                },
                (name.height + 3.0 * pad).max(min_height),
            )
        } else {
            (
                columns.iter().sum(),
                header_height + rows.iter().map(|(_, h)| h).sum::<f64>(),
            )
        };
        // A missing comment column leaves its cells past the right edge.
        let overhang = if !node_html && !rows.is_empty() && !have[3] {
            pad / 2.0
        } else {
            0.0
        };
        Self {
            source_index: i,
            name,
            name_text,
            columns,
            rows,
            raw_rows,
            header_height,
            label_padding: pad,
            text_padding: text_pad,
            min_width_applied,
            width,
            height,
            overhang,
        }
    }
}

/// Renders an Entity Relationship diagram to SVG.
pub fn render(chart: &Er, options: &RenderOptions) -> String {
    let config = &chart.config;
    let vars = ThemeVars::resolve(config, "er");
    let font_size = parse_px(&vars.get("fontSize")).unwrap_or(16.0);
    let er = |key| config.lookup("er", key);
    let setting = |key, default| positive(er(key), default);
    let neo = config.look.as_deref().unwrap_or("neo") == "neo";
    let look = config.look.as_deref().unwrap_or("neo");
    let seed = config.hand_drawn_seed();
    // The hand-drawn look, with a seed: rough.js shapes as Mermaid draws them.
    let hand_drawn = look == "handDrawn" && seed != 0;
    let hd = hand_drawn.then(|| rough::Options::mermaid_node(1.3, seed));
    let padding = setting("diagramPadding", 20.0);
    let cell_padding = setting("entityPadding", 15.0)
        * if er("htmlLabels").and_then(Value::as_bool) == Some(true) {
            1.0
        } else {
            1.25
        };
    let responsive = er("useMaxWidth").and_then(Value::as_bool).unwrap_or(true);
    // `labelHelper` reads the top-level `htmlLabels`; link labels fall back
    // to `flowchart.htmlLabels` (`getEffectiveHtmlLabels`).
    let top_html = config.raw.as_ref().and_then(|r| r.get("htmlLabels"));
    let node_html = top_html.is_none_or(evaluate);
    let edge_html = top_html
        .filter(|v| !matches!(v, Value::Null))
        .or_else(|| {
            config
                .raw
                .as_ref()
                .and_then(|r| r.path("flowchart.htmlLabels"))
        })
        .is_none_or(evaluate);

    let group_ids: BTreeMap<_, _> = chart
        .subgraphs
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id.as_str(), i))
        .collect();
    let titles: Vec<_> = chart
        .subgraphs
        .iter()
        .map(|g| Label::new(&g.title, font_size))
        .collect();
    // The background copies of hand-drawn entities replace their own
    // styles (`cssStyles`), not their classes'.
    let background = vars.s("background");
    let bg_own = ["stroke: none".to_string(), format!("fill: {background}")];
    let make_boxes = |own: Option<&[String]>| -> Vec<EntityBox> {
        chart
            .entities
            .iter()
            .enumerate()
            .filter(|(_, e)| !group_ids.contains_key(e.name.as_str()))
            .map(|(i, e)| {
                EntityBox::new(
                    chart,
                    i,
                    font_size,
                    padding
                        * if e.attributes.is_empty()
                            || er("htmlLabels").and_then(Value::as_bool) == Some(true)
                        {
                            1.0
                        } else {
                            1.25
                        },
                    cell_padding,
                    (
                        setting("minEntityWidth", 100.0),
                        setting("minEntityHeight", 75.0),
                    ),
                    node_html,
                    own,
                )
            })
            .collect()
    };
    let boxes = make_boxes(None);
    let bg_boxes = if hand_drawn {
        make_boxes(Some(&bg_own))
    } else {
        Vec::new()
    };
    let edges: Vec<_> = chart
        .relationships
        .iter()
        .map(|r| {
            if !edge_html {
                return (r, Label::svg(&r.label, font_size, 200.0, true, true));
            }
            let mut label = Label::new(&r.label, font_size);
            label.fit(200.0);
            (r, label)
        })
        .collect();

    let grid = config.layout.as_deref() == Some("grid");
    let layered = config.layout.as_deref() == Some("layered");
    let wrapping_width = config
        .raw
        .as_ref()
        .and_then(|r| r.path("flowchart.wrappingWidth"))
        .and_then(Value::as_f64)
        .unwrap_or(120.0);
    let id = options.id_prefix.as_str();
    let color_slots = color_slots(&vars);
    // The entities. Under the hand-drawn look, Mermaid draws a plain copy of
    // each one first (its `-background`), in entity order, then the rough
    // ones as their async drawing completes: fewer attributes first.
    let mut node_order: Vec<(usize, BoxMode)> = Vec::with_capacity(boxes.len() * 2);
    if hand_drawn {
        node_order.extend((0..boxes.len()).map(|i| (i, BoxMode::Background)));
        let mut sorted: Vec<usize> = (0..boxes.len()).collect();
        sorted.sort_by_key(|&i| boxes[i].rows.len());
        node_order.extend(sorted.into_iter().map(|i| (i, BoxMode::HandDrawn)));
    } else {
        node_order.extend((0..boxes.len()).map(|i| (i, BoxMode::Classic)));
    }
    // Each node group's content, drawn before the layout, which measures
    // it, with the box of its rough outlines.
    let mut drawn: Vec<(usize, BoxMode, String, Option<rough::RectF>)> =
        Vec::with_capacity(node_order.len());
    for &(i, mode) in &node_order {
        let entity = if mode == BoxMode::Background {
            &bg_boxes[i]
        } else {
            &boxes[i]
        };
        let raw = &chart.entities[entity.source_index];
        let rect = Rect::around(Point { x: 0.0, y: 0.0 }, entity.width, entity.height);
        let own = if mode == BoxMode::Background {
            &bg_own[..]
        } else {
            &raw.styles
        };
        let styles = ordered_styles(&raw.classes, own, &chart.class_defs);
        let (label_style, node_style) = split_styles(&styles);
        let (group_style, node_style) = match mode {
            BoxMode::Background => (bg_own.concat(), node_style),
            // `erBox` joins the styles with nothing, `drawRect` with commas.
            BoxMode::HandDrawn if entity.rows.is_empty() => (raw.styles.join(","), String::new()),
            BoxMode::HandDrawn => (raw.styles.concat(), String::new()),
            BoxMode::Classic => (node_style.clone(), node_style),
        };
        // `userNodeOverrides`: the rough fill and stroke.
        let style_of = |key: &str| {
            styles
                .iter()
                .find(|(k, v)| k == key && !v.is_empty())
                .map(|(_, v)| v.clone())
        };
        let fill = style_of("fill").unwrap_or_else(|| vars.s("mainBkg"));
        let stroke = style_of("stroke").unwrap_or_else(|| vars.s("nodeBorder"));
        let mut inner = String::new();
        let out = &mut inner;
        let mut local: Option<rough::RectF> = None;
        if let (true, Some((lines, b))) = (entity.rows.is_empty(), &entity.name.svg) {
            // `drawRect` with SVG text, which `erBox` then centers.
            write_rect_container(
                out,
                mode,
                &rect,
                &node_style,
                &group_style,
                hd.as_ref(),
                (&fill, &stroke),
                &mut local,
            );
            let _ = write!(
                out,
                r#"<g class="label" style="{}" transform="translate(0, {})"><rect></rect>{}</g></g>"#,
                esc(&label_style),
                js_num(-b.h / 2.0),
                svg_label::group(
                    lines,
                    false,
                    r#" style="stroke: none""#,
                    &crate::flowchart::neo::node_text_style(&label_style),
                    &format!(r#" transform="translate({}, 0)""#, js_num(-b.w / 2.0))
                )
            );
            drawn.push((i, mode, inner, local));
            continue;
        }
        if entity.rows.is_empty() {
            write_rect_container(
                out,
                mode,
                &rect,
                &node_style,
                &group_style,
                hd.as_ref(),
                (&fill, &stroke),
                &mut local,
            );
            unite_label(
                &mut local,
                -entity.name.width / 2.0,
                -entity.name.height / 2.0,
                entity.name.width,
                entity.name.height,
            );
            let _ = write!(
                out,
                r#"<g class="label" style="{}" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}">"#,
                esc(&label_style),
                js_num(-entity.name.width / 2.0),
                js_num(-entity.name.height / 2.0),
                js_num(entity.name.width),
                js_num(entity.name.height)
            );
            let max_width = if entity.min_width_applied {
                entity.width
            } else {
                120.0
            };
            write_label_div(
                out,
                &styles,
                &label_style,
                &format!(
                    "{} line-height: 1.5; max-width: {}px; text-align: center;",
                    if entity.name.wrapped {
                        "display: table; white-space: break-spaces;"
                    } else {
                        "display: table-cell; white-space: nowrap;"
                    },
                    js_num(max_width)
                ),
                if entity.name.wrapped {
                    format!(" width: {}px;", js_num(max_width))
                } else {
                    String::new()
                },
                "nodeLabel markdown-node-label",
                &entity.name.html(),
            );
            out.push_str("</foreignObject></g></g>");
            drawn.push((i, mode, inner, local));
            continue;
        }
        let rough = match mode {
            BoxMode::HandDrawn => hd.clone(),
            _ => (seed != 0).then(|| rough::Options::mermaid_classic(1.3, seed)),
        };
        write_entity_box(
            out,
            entity,
            &vars,
            &group_style,
            &node_style,
            &label_style,
            rough.as_ref(),
            (mode == BoxMode::Background).then_some(background.as_str()),
            (mode == BoxMode::HandDrawn).then_some((fill.as_str(), stroke.as_str())),
            &mut local,
        );
        out.push_str("</g>");
        drawn.push((i, mode, inner, local));
    }

    let mut measured: Vec<Option<rough::RectF>> = vec![None; boxes.len()];
    for (i, mode, _, local) in &drawn {
        if *mode == BoxMode::HandDrawn {
            measured[*i] = *local;
        }
    }
    let mut data = super::layout::layout_data(
        chart,
        &boxes
            .iter()
            .enumerate()
            .map(|(k, b)| {
                // Under the hand-drawn look, `insertMeasuredNode` measures
                // the rough outlines, which stray outside the box, and the
                // SVG text of a missing column past its right edge.
                if let Some(r) = measured[k] {
                    return super::layout::EntitySize {
                        index: b.source_index,
                        width: f64::from(r.w),
                        height: f64::from(r.h),
                    };
                }
                super::layout::EntitySize {
                    index: b.source_index,
                    // `getBBox()` measures in single precision.
                    width: f64::from((b.width + b.overhang) as f32),
                    height: f64::from(b.height as f32),
                }
            })
            .collect::<Vec<_>>(),
        // The titles are measured wrapped at `flowchart.wrappingWidth`
        // (on one line under `layered`, which sizes a subgraph from it).
        &titles
            .iter()
            .map(|t| {
                if layered {
                    return (t.width, t.height);
                }
                let mut t = t.clone();
                t.fit(wrapping_width);
                (t.width, t.height)
            })
            .collect::<Vec<_>>(),
        &edges
            .iter()
            .map(|(r, label)| (!r.label.is_empty()).then_some((label.width, label.height)))
            .collect::<Vec<_>>(),
    );
    // `layered`: the routed edges, by `data.edges` index.
    let mut routed: Option<Vec<Option<RoutedEdge>>> = None;
    if layered {
        let raw = config.raw.as_ref();
        // `erRenderer-unified.ts` sets `flowchart.nodeSpacing` to
        // `conf.nodeSpacing || 140`, and the rank spacing to `|| 80`.
        let mut settings = layered_mermaid::Settings::from_config(raw, None, None);
        settings.flowchart_node_spacing = layered_mermaid::or_default(raw, "er.nodeSpacing", 140.0);
        settings.flowchart_rank_spacing = layered_mermaid::or_default(raw, "er.rankSpacing", 80.0);
        // A failed run leaves `data` as it was (and Mermaid falls back to
        // dagre; this falls back to ELK).
        if let Ok(routes) = layered_mermaid::run(&mut data, &settings) {
            data.elk = Some(layered_mermaid::line_hops_config(raw));
            routed = Some(layered_mermaid::routed_edges(&data, routes));
        }
    }
    // grid: the labels become `labelRect` helper nodes, measured as node
    // labels (plain text, wrapped at `flowchart.wrappingWidth`).
    let helper_labels: Vec<Option<Label>> = if grid {
        chart
            .relationships
            .iter()
            .map(|r| {
                (!r.label.is_empty()).then(|| {
                    if node_html {
                        let mut l = Label::new(&r.label, font_size);
                        l.fit(wrapping_width);
                        l
                    } else {
                        Label::svg(&r.label, font_size, wrapping_width, false, false)
                    }
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    // A failed layout leaves the positions unset: everything is drawn at
    // the origin rather than not at all.
    let mut painted = Vec::new();
    if grid {
        if let Ok(p) = crate::grid::lay_out(&mut data, |k| {
            helper_labels[k].as_ref().map(|l| (l.width, l.height))
        }) {
            painted = p;
        }
    } else if routed.is_none() {
        let _ = mermaid::layout(&mut data);
    }
    #[cfg(test)]
    super::layout::LAST.with(|l| *l.borrow_mut() = Some(data.clone()));
    let laid_out: BTreeMap<&str, &mermaid::Node> =
        data.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    // A laid out node's box (its center and laid out size).
    let frame = |id: &str| {
        let node = laid_out.get(id);
        let get = |f: fn(&mermaid::Node) -> Option<f64>| node.and_then(|n| f(n)).unwrap_or(0.0);
        Rect::around(
            Point {
                x: get(|n| n.x),
                y: get(|n| n.y),
            },
            get(|n| n.width),
            get(|n| n.height),
        )
    };
    let entity_center = |entity: &EntityBox| {
        let name = &chart.entities[entity.source_index].name;
        frame(&format!("entity-{name}-{}", entity.source_index)).center()
    };
    let routes: Vec<Option<Vec<Point>>> = data
        .edges
        .iter()
        .enumerate()
        .map(|(k, e)| {
            let points = if grid {
                painted.get(k)?.as_ref().map(|p| &p.points)
            } else {
                e.points.as_ref()
            };
            points.map(|pts| {
                pts.iter()
                    .map(|p| Point { x: p.x, y: p.y })
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let label_centers: Vec<Option<Point>> = data
        .edges
        .iter()
        .zip(&edges)
        .map(|(e, (r, _))| {
            if r.label.is_empty() || grid {
                return None;
            }
            Some(Point {
                x: e.x.unwrap_or(0.0),
                y: e.y.unwrap_or(0.0),
            })
        })
        .collect();
    // grid: the label helper nodes' centers.
    let helper_centers: Vec<Option<Point>> = data
        .edges
        .iter()
        .map(|e| {
            let id = e.label_node_id.as_deref()?;
            let n = laid_out.get(id)?;
            Some(Point { x: n.x?, y: n.y? })
        })
        .collect();

    // The paths, with the line hops Mermaid draws after painting.
    let mut paths: Vec<Option<(String, String)>> = routes
        .iter()
        .zip(&data.edges)
        .zip(&edges)
        .enumerate()
        .map(|(k, ((route, e), (r, _)))| {
            let points = route.as_ref().filter(|p| p.len() >= 2)?;
            let dashed = !r.identifying;
            if let Some(p) = painted.get(k).and_then(Option::as_ref) {
                // grid edges carry no style: `[undefined]`.
                let style = format!(
                    "stroke-dasharray: {}; stroke-dashoffset: 0;undefined;;;undefined",
                    dash_array(path_length(&p.d), dashed)
                );
                return Some((p.d.clone(), style));
            }
            if let Some(re) = routed.as_ref().and_then(|v| v[k].as_ref()) {
                // The layered edges have no style (`[undefined]`).
                let d = re.path.d.clone();
                let len = f64::from(crate::flowchart::path_length::total_length(&d));
                let style = format!(
                    "stroke-dasharray: {}; stroke-dashoffset: 0;undefined;;;undefined",
                    dash_array(len, dashed)
                );
                return Some((d, style));
            }
            let d = if e.curve.as_deref() == Some("linear") {
                linear_path(points)
            } else {
                elk::rounded_path(points)
            };
            let style = format!(
                "stroke-dasharray: {}; stroke-dashoffset: 0;fill:none;;;fill:none",
                dash_array(path_length(&d), dashed)
            );
            Some((d, style))
        })
        .collect();
    let rendered: Vec<(usize, RenderedEdgePath)> = paths
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let (d, style) = p.as_ref()?;
            Some((
                i,
                RenderedEdgePath {
                    id: data.edges[i].id.clone(),
                    data_points: if grid {
                        routes[i]
                            .as_ref()
                            .map(|r| r.iter().map(|p| mermaid::P::new(p.x, p.y)).collect())
                    } else {
                        data.edges[i].points.clone()
                    },
                    d: d.clone(),
                    style: style.clone(),
                },
            ))
        })
        .collect();
    let rendered_paths: Vec<_> = rendered.iter().map(|(_, p)| p.clone()).collect();
    let hops = if grid {
        crate::elk::mermaid::line_hops::apply_grid_line_jumps(&data, &rendered_paths)
    } else {
        apply_elk_line_jumps(&data, &rendered_paths)
    };
    for hop in hops {
        let i = rendered[hop.path].0;
        if let Some((d, style)) = &mut paths[i] {
            if let Some((s, e)) = hop.dasharray {
                let len = if routed.is_some() {
                    f64::from(crate::flowchart::path_length::total_length(&hop.d))
                } else {
                    path_length(&hop.d)
                };
                *style = rewrite_dasharray_style(style, len, s, e);
            }
            *d = hop.d;
        }
    }

    // The hand-drawn look: `rc.path(linePath, { roughness: 0.3, seed })`.
    let mut edge_bounds: Vec<Option<rough::RectF>> = Vec::new();
    if hand_drawn {
        let mut o = rough::Options::default();
        o.roughness = 0.3;
        o.seed = seed;
        edge_bounds = paths
            .iter_mut()
            .map(|p| {
                let (d, style) = p.as_mut()?;
                let shape = rough::path(d, &o);
                *d = shape.sets.first().map(|s| s.to_path()).unwrap_or_default();
                *style = if grid || routed.is_some() {
                    ";undefined".to_string()
                } else {
                    ";fill:none".to_string()
                };
                shape.bbox().map(rough::RectF::from_f64)
            })
            .collect();
    }

    // The subgraph frames as `insertCluster` draws them: at least as wide as
    // the title and its padding.
    // Their titles are laid out at the laid out width.
    let cluster_order = if routed.is_some() {
        // `render.ts` `paintOrder`.
        layered_mermaid::paint_order(&data.nodes)
    } else {
        (0..data.nodes.len()).collect()
    };
    let clusters: Vec<(usize, Rect, f64, Label)> = cluster_order
        .iter()
        .map(|&k| &data.nodes[k])
        .filter(|n| n.is_group)
        .filter_map(|node| {
            let &i = group_ids.get(node.id.as_str())?;
            let laid = frame(&node.id);
            let padding = node.padding.unwrap_or(0.0);
            let mut title = titles[i].clone();
            title.fit(laid.w);
            let w = if laid.w <= title.width + padding {
                title.width + padding
            } else {
                laid.w
            };
            Some((
                i,
                Rect {
                    x: laid.center().x - w / 2.0,
                    w,
                    ..laid
                },
                laid.w,
                title,
            ))
        })
        .collect();

    // The union of the rough outlines, in diagram coordinates.
    let mut rough_bounds: Option<rough::RectF> = None;
    let mut nodes_out = String::with_capacity(8 * 1024);
    for (i, mode, inner, local) in &drawn {
        let (i, mode) = (*i, *mode);
        let out = &mut nodes_out;
        let entity = &boxes[i];
        let raw = &chart.entities[entity.source_index];
        let center = Rect::around(entity_center(entity), entity.width, entity.height).center();
        let _ = write!(
            out,
            r#"<g class="{} {}" id="{}-entity-{}-{}{}""#,
            if mode == BoxMode::HandDrawn {
                "rough-node"
            } else {
                "node"
            },
            esc(&raw.classes.join(" ")),
            esc(id),
            esc(&raw.name),
            entity.source_index,
            if mode == BoxMode::Background {
                "-background"
            } else {
                ""
            },
        );
        if color_slots > 0 {
            let _ = write!(out, r#" data-color-id="color-{}""#, i % color_slots);
        }
        if mode != BoxMode::Background {
            let _ = write!(out, r#" data-look="{}""#, esc(look));
        }
        let _ = write!(
            out,
            r#" transform="translate({}, {})">"#,
            js_num(center.x),
            js_num(center.y)
        );
        out.push_str(inner);
        push_bounds(&mut rough_bounds, center, *local);
    }
    // The hand-drawn frames: `rc.path(createRoundedRectPathD(..))`.
    let cluster_frames: Vec<Option<(String, rough::RectF)>> = clusters
        .iter()
        .map(|(_, rect, _, _)| {
            let mut o = hd.clone()?;
            o.fill_weight = 3.0;
            // `createRoundedRectPathD` with no radius.
            let (x0, y0, x1, y1) = (
                js_num(rect.x),
                js_num(rect.y),
                js_num(rect.x + rect.w),
                js_num(rect.y + rect.h),
            );
            let shape = rough::path(
                &format!(
                    "M {x0} {y0} H {x1} A 0 0 0 0 1 {x1} {y0} V {y1} A 0 0 0 0 1 {x1} {y1} H {x0} A 0 0 0 0 1 {x0} {y1} V {y0} A 0 0 0 0 1 {x0} {y0} Z"
                ),
                &o,
            );
            let (fill, border) = (vars.s("clusterBkg"), vars.s("clusterBorder"));
            let mut out = String::from("<g>");
            for set in &shape.sets {
                let (stroke, width) = if set.kind == rough::SetKind::FillSketch {
                    (&fill, "3")
                } else {
                    (&border, "1.3")
                };
                let _ = write!(
                    out,
                    r#"<path d="{}" stroke="{}" stroke-width="{width}" fill="none" stroke-dasharray="0 0" style=""></path>"#,
                    set.to_path(),
                    esc(stroke)
                );
            }
            out.push_str("</g>");
            Some((out, rough::RectF::from_f64(shape.bbox()?)))
        })
        .collect();
    // `getBBox()` of the drawing: empty boxes do not count.
    let mut bbox = BBox::default();
    for ((_, rect, _, title), frame) in clusters.iter().zip(&cluster_frames) {
        match frame {
            Some((_, r)) => bbox.add_rect(
                f64::from(r.x),
                f64::from(r.y),
                f64::from(r.w),
                f64::from(r.h),
            ),
            None => bbox.add_rect(rect.x, rect.y, rect.w, rect.h),
        }
        bbox.add_rect(
            rect.center().x - title.width / 2.0,
            rect.y,
            title.width,
            title.height,
        );
    }
    for entity in &boxes {
        let c = entity_center(entity);
        // The node's `translate` and its rectangle, read in single precision.
        let f = |v: f64| v as f32;
        bbox.add_rect(
            f64::from(f(c.x) + f(-entity.width / 2.0)),
            f64::from(f(c.y) + f(-entity.height / 2.0)),
            f64::from(f(entity.width) + f(entity.overhang)),
            f64::from(f(entity.height)),
        );
    }
    if let Some(r) = rough_bounds {
        bbox.add_rect(
            f64::from(r.x),
            f64::from(r.y),
            f64::from(r.w),
            f64::from(r.h),
        );
    }
    for (k, p) in paths.iter().enumerate() {
        let Some((d, _)) = p else { continue };
        if let Some(r) = edge_bounds.get(k) {
            if let Some(r) = r {
                bbox.add_rect(
                    f64::from(r.x),
                    f64::from(r.y),
                    f64::from(r.w),
                    f64::from(r.h),
                );
            }
            continue;
        }
        match routed.as_ref().and_then(|v| v[k].as_ref()) {
            Some(re) => re.drawn_points().for_each(|p| bbox.add_point(p.x, p.y)),
            None => path_bbox(d, &mut bbox),
        }
    }
    for (center, (r, label)) in label_centers.iter().zip(&edges) {
        if let Some(c) = center {
            if !r.label.trim().is_empty() {
                bbox.add_rect(
                    c.x - label.width / 2.0,
                    c.y - label.height / 2.0,
                    label.width,
                    label.height,
                );
            }
        }
    }
    for (c, l) in helper_centers.iter().zip(&helper_labels) {
        if let (Some(c), Some(l)) = (c, l) {
            bbox.add_rect(c.x - l.width / 2.0, c.y - l.height / 2.0, l.width, l.height);
        }
    }
    let (mut x0, mut y0, mut x1, mut y1) = bbox.bounds();
    let title = chart.title.as_deref().filter(|s| !s.trim().is_empty());
    let title_x = (x0 + x1) / 2.0;
    let title_margin = setting("titleTopMargin", 25.0);
    if let Some(t) = title {
        let tw = arial_bbox_width(t, font_size);
        x0 = x0.min(title_x - tw / 2.0);
        x1 = x1.max(title_x + tw / 2.0);
        y0 = y0.min(-title_margin - 0.905 * font_size);
        y1 = y1.max(-title_margin + 0.212 * font_size);
    }
    // `getBBox()` is single precision.
    let (mut x0, mut y0) = (f64::from(x0 as f32), f64::from(y0 as f32));
    // A union of boxes is one ulp wider when its far edge falls short.
    let mut united = rough::RectF::from_bounds(x0 as f32, y0 as f32, x1 as f32, y1 as f32);
    // Under the hand-drawn look, the rough outlines' ulps decide: the box is
    // united as Chromium does, group by group.
    if hand_drawn && title.is_none() {
        let mut root: Option<rough::RectF> = None;
        let mut group: Option<rough::RectF> = None;
        for ((_, rect, _, title), frame) in clusters.iter().zip(&cluster_frames) {
            let mut c = frame.as_ref().map(|(_, r)| *r);
            unite_label(
                &mut c,
                rect.x + (rect.w - title.width) / 2.0,
                rect.y,
                title.width,
                title.height,
            );
            if let Some(c) = c {
                unite(&mut group, c);
            }
        }
        let mut groups = vec![group];
        groups.push(edge_bounds.iter().flatten().fold(None, |mut g, r| {
            unite(&mut g, *r);
            g
        }));
        let mut group = None;
        for (center, (r, label)) in label_centers.iter().zip(&edges) {
            let Some(c) = center else { continue };
            let mut inner = None;
            let (tx, ty) = match &label.svg {
                Some((_, b)) => {
                    unite(
                        &mut inner,
                        rough::RectF::from_f64((b.x - 2.0, b.y - 2.0, b.w + 4.0, b.h + 4.0)),
                    );
                    unite(&mut inner, rough::RectF::from_f64((b.x, b.y, b.w, b.h)));
                    (-(b.x + b.w / 2.0), -(b.y + b.h / 2.0))
                }
                None if r.label.trim().is_empty() => continue,
                None => {
                    unite_label(&mut inner, 0.0, 0.0, label.width, label.height);
                    (-label.width / 2.0, -label.height / 2.0)
                }
            };
            if let Some(i) = inner {
                unite(&mut group, translated(translated(i, tx, ty), c.x, c.y));
            }
        }
        groups.push(group);
        let mut group = None;
        for (i, _, _, local) in &drawn {
            let entity = &boxes[*i];
            let center = Rect::around(entity_center(entity), entity.width, entity.height).center();
            if let Some(l) = local {
                unite(&mut group, translated(*l, center.x, center.y));
            }
        }
        groups.push(group);
        for g in groups.into_iter().flatten() {
            unite(&mut root, g);
        }
        if let Some(r) = root {
            (x0, y0) = (f64::from(r.x), f64::from(r.y));
            united = r;
        }
    }
    let width = f64::from(united.w) + 16.0;
    let height = f64::from(united.h) + 16.0;

    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &vars,
        look,
        svg_id: &svg_id,
    };
    let css = stylesheet(
        &style_options,
        &er_styles(&style_options),
        &user_styles(config),
    );
    let stroke_width = vars.s("strokeWidth");

    let mut body = String::with_capacity(16 * 1024);
    write_markers(&mut body, id, neo, &stroke_width, &vars);

    body.push_str(r#"<g class="root"><g class="clusters">"#);
    for (&(i, rect, laid_w, ref title), frame) in clusters.iter().zip(&cluster_frames) {
        let group = &chart.subgraphs[i];
        let styles = ordered_styles(&group.classes, &group.styles, &chart.class_defs);
        let (label_style, node_style) = split_styles(&styles);
        let classes = group.classes.join(" ");
        let _ = write!(
            body,
            r#"<g class="{}" id="{}-{}" data-look="{}">"#,
            esc(&if classes.is_empty() {
                "cluster".to_string()
            } else {
                format!("cluster {classes}")
            }),
            esc(id),
            esc(&group.id),
            esc(look),
        );
        match frame {
            Some((svg, _)) => body.push_str(svg),
            None => {
                let _ = write!(
                    body,
                    r#"<rect style="{}" x="{}" y="{}" width="{}" height="{}"></rect>"#,
                    esc(&node_style),
                    js_num(rect.x),
                    js_num(rect.y),
                    js_num(rect.w),
                    js_num(rect.h),
                );
            }
        }
        let _ = write!(
            body,
            r#"<g class="cluster-label" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="{}"><span class="nodeLabel""#,
            js_num(rect.x + (rect.w - title.width) / 2.0),
            js_num(rect.y),
            js_num(title.width),
            js_num(title.height),
            // `createText` with the laid out width: a title that reaches it
            // is laid out in a fixed-width table.
            if title.wrapped {
                format!(
                    "display: table; white-space: break-spaces; line-height: 1.5; max-width: {0}px; text-align: center; width: {0}px;",
                    css_num(laid_w)
                )
            } else {
                format!(
                    "display: table-cell; white-space: nowrap; line-height: 1.5; max-width: {}px; text-align: center;",
                    css_num(laid_w)
                )
            }
        );
        if !label_style.is_empty() {
            let _ = write!(body, r#" style="{}""#, esc(&label_style));
        }
        let _ = write!(
            body,
            ">{}</span></div></foreignObject></g></g>",
            title.html()
        );
    }

    body.push_str(r#"</g><g class="edges edgePaths">"#);
    for (i, (edge, _)) in edges.iter().enumerate() {
        let (Some((d, style)), Some(points)) = (&paths[i], &routes[i]) else {
            continue;
        };
        let edge_id = &data.edges[i].id;
        let _ = write!(
            body,
            r#"<path d="{d}" {}id="{}-{}" class="edge-thickness-normal edge-pattern-{}{} relationshipLine" style="{}" data-edge="true" data-et="edge" data-id="{}" data-points="{}" data-look="{}""#,
            if hand_drawn {
                r##"stroke="#000" stroke-width="1" fill="none" "##
            } else {
                ""
            },
            esc(id),
            esc(edge_id),
            if edge.identifying { "solid" } else { "dashed" },
            if hand_drawn { " transition" } else { "" },
            esc(style),
            esc(edge_id),
            base64(
                match routed.as_ref().and_then(|v| v[i].as_ref()) {
                    Some(re) => crate::layered::route_path::points_json(&re.route),
                    None => points_json(points),
                }
                .as_bytes()
            ),
            esc(look)
        );
        for (kind, side, attr) in [
            (edge.from_cardinality, "Start", "start"),
            (edge.to_cardinality, "End", "end"),
        ] {
            if let Some(marker) = marker_name(kind) {
                let _ = write!(
                    body,
                    r#" marker-{attr}="url(#{}_er-{marker}{side})""#,
                    esc(id)
                );
            }
        }
        body.push_str("></path>");
    }

    body.push_str(r#"</g><g class="edgeLabels">"#);
    for (i, ((edge, label), center)) in edges.iter().zip(&label_centers).enumerate() {
        let Some(c) = center else {
            continue;
        };
        let edge_id = &data.edges[i].id;
        if let Some((lines, b)) = &label.svg {
            let _ = write!(
                body,
                r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{}" transform="translate({}, {})">{}</g></g>"#,
                js_num(c.x),
                js_num(c.y),
                esc(edge_id),
                js_num(-(b.x + b.w / 2.0)),
                js_num(-(b.y + b.h / 2.0)),
                svg_label::group(
                    lines,
                    true,
                    &format!(
                        r#" style="" x="{}" y="{}" width="{}" height="{}""#,
                        js_num(b.x - 2.0),
                        js_num(b.y - 2.0),
                        js_num(b.w + 4.0),
                        js_num(b.h + 4.0)
                    ),
                    "",
                    ""
                )
            );
            continue;
        }
        let html = label.html();
        let _ = write!(
            body,
            r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{}" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" class="labelBkg" style="{}"><span class="edgeLabel">{}</span></div></foreignObject></g></g>"#,
            js_num(c.x),
            js_num(c.y),
            esc(edge_id),
            js_num(-label.width / 2.0),
            js_num(-label.height / 2.0),
            js_num(label.width),
            js_num(label.height),
            if label.wrapped {
                "display: table; white-space: break-spaces; line-height: 1.5; max-width: 200px; text-align: center; width: 200px;"
            } else {
                "display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 200px; text-align: center;"
            },
            if edge.label.trim().is_empty() {
                String::new()
            } else {
                html
            }
        );
    }

    body.push_str(r#"</g><g class="nodes">"#);
    body.push_str(&nodes_out);
    // grid: the label helper nodes, after the entities.
    for (k, (c, l)) in helper_centers.iter().zip(&helper_labels).enumerate() {
        let (Some(c), Some(l), Some(helper)) = (c, l, data.edges[k].label_node_id.as_deref())
        else {
            continue;
        };
        let _ = write!(
            body,
            r#"<g class="label edgeLabel" id="{}" transform="translate({}, {})"><rect width="0.1" height="0.1"></rect><g class="label" style="" transform="translate({}, {})"><rect></rect>"#,
            esc(helper),
            js_num(c.x),
            js_num(c.y),
            js_num(-(l.width / 2.0) - l.svg.as_ref().map_or(0.0, |(_, b)| b.x)),
            js_num(-(l.height / 2.0) - l.svg.as_ref().map_or(0.0, |(_, b)| b.y)),
        );
        if let Some((lines, _)) = &l.svg {
            body.push_str(&svg_label::group(
                lines,
                false,
                r#" style="stroke: none""#,
                "",
                "",
            ));
        } else {
            let _ = write!(
                body,
                r#"<foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="{}"><span class="nodeLabel">{}</span></div></foreignObject>"#,
                js_num(l.width),
                js_num(l.height),
                if l.wrapped {
                    format!("display: table; white-space: break-spaces; line-height: 1.5; max-width: {0}px; text-align: center; width: {0}px;", css_num(wrapping_width))
                } else {
                    format!("display: table-cell; white-space: nowrap; line-height: 1.5; max-width: {}px; text-align: center;", css_num(wrapping_width))
                },
                l.html()
            );
        }
        body.push_str("</g></g>");
    }
    body.push_str("</g></g>");

    let mut dom = doc::root(id);
    dom.attr(Dom::ROOT, "class", "erDiagram");
    doc::configure_size(&mut dom, js_num(height), js_num(width), responsive);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(x0 - 8.0),
            js_num(y0 - 8.0),
            js_num(width),
            js_num(height)
        ),
    );
    dom.append_raw(1, body);
    let mut tail = look_defs(id, &vars);
    if let Some(t) = title {
        let _ = write!(
            tail,
            r#"<text text-anchor="middle" x="{}" y="{}" class="erDiagramTitleText">{}</text>"#,
            js_num(title_x),
            js_num(-title_margin),
            esc_text(t)
        );
    }
    dom.append_raw(Dom::ROOT, tail);
    doc::finish(
        dom,
        id,
        "er",
        chart.acc_title.as_deref(),
        chart.acc_descr.as_deref(),
        css,
    )
}

/// An entity box cell set as SVG text by `addText`: Markdown, wrapped a
/// little wider than its text.
fn svg_cell(raw: &str, size: f64) -> Label {
    // Generic types (`type~T~`) are written with escaped brackets, which
    // `addText` then unescapes in the first row's `textContent`, flattening
    // its words.
    let g = generic(raw);
    let text = if g == raw {
        g
    } else {
        g.replace('<', "&lt;").replace('>', "&gt;")
    };
    let mut label = Label::svg(
        &text,
        size,
        calculate_text_width(&text, 16.0) + 100.0,
        true,
        false,
    );
    if text.contains("&lt;") || text.contains("&gt;") {
        if let Some((lines, bbox)) = label.svg.as_mut() {
            if let Some(first) = lines.first_mut() {
                let shown: String = first
                    .iter()
                    .enumerate()
                    .map(|(i, (w, _))| if i == 0 { w.clone() } else { format!(" {w}") })
                    .collect();
                *first = vec![(shown, FontStyle::Regular)];
                *bbox = svg_label::bbox(lines, size, false, false);
                label.width = bbox.w;
                label.height = bbox.h;
                label.flat = true;
            }
        }
    }
    label
}

/// Mermaid's `evaluate`: false for `false`, `null` and `0`.
fn evaluate(v: &Value) -> bool {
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

/// `insertLookDefs`: the drop shadow filters, and the gradient of themes
/// that use one.
fn look_defs(id: &str, vars: &ThemeVars) -> String {
    let id = esc(id);
    let flood = if vars.name.contains("dark") {
        "#FFFFFF"
    } else {
        "#000000"
    };
    let mut out = String::new();
    for (suffix, size, offset) in [("", "130%", 4), ("-small", "150%", 2)] {
        let _ = write!(
            out,
            r#"<defs><filter id="{id}-drop-shadow{suffix}" height="{size}" width="{size}"><feDropShadow dx="{offset}" dy="{offset}" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs>"#
        );
    }
    if vars.get("useGradient").truthy() {
        let _ = write!(
            out,
            r#"<linearGradient id="{id}-gradient" gradientUnits="objectBoundingBox" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="{}" stop-opacity="1"></stop><stop offset="100%" stop-color="{}" stop-opacity="1"></stop></linearGradient>"#,
            esc(&vars.s("gradientStart")),
            esc(&vars.s("gradientStop"))
        );
    }
    out
}

fn positive(value: Option<&Value>, default: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .unwrap_or(default)
}

/// The leading number of a CSS length (`"14px"`).
fn parse_px(v: &V) -> Option<f64> {
    match v {
        V::Num(n) => Some(*n),
        V::Str(s) => s.trim().trim_end_matches("px").trim().parse().ok(),
        _ => None,
    }
    .filter(|n: &f64| n.is_finite() && *n > 0.0)
}

/// Escapes an attribute value the way `XMLSerializer` does.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape_attr(s, &mut out);
    out
}

fn esc_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape_text(s, &mut out);
    out
}

/// A number as CSSOM serializes a length: at most six significant digits.
fn css_num(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let digits = 6 - 1 - v.abs().log10().floor() as i32;
    let s = if digits > 0 {
        format!("{:.*}", digits as usize, v)
    } else {
        format!("{}", v.round())
    };
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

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
            'M' | 'L' | 'Q' | 'A' => {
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
            'A' => {
                let arc: Vec<f32> = (0..7)
                    .map(|k| nums.get(at + k).copied().unwrap_or(0.0))
                    .collect();
                for curve in arc_to_cubics(cur, &arc) {
                    total += cubic(curve);
                    cur = curve[3];
                }
                cur = if cur == (0.0, 0.0) {
                    (arc[5], arc[6])
                } else {
                    cur
                };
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

/// Blink's `SVGPathNormalizer::DecomposeArcToCubic`: the cubic curves an
/// arc (`rx ry angle large sweep x y`) from `from` is drawn with.
fn arc_to_cubics(from: (f32, f32), arc: &[f32]) -> Vec<[(f32, f32); 4]> {
    let (mut rx, mut ry) = (arc[0].abs(), arc[1].abs());
    let angle = f64::from(arc[2]);
    let (large, sweep) = (arc[3] != 0.0, arc[4] != 0.0);
    let to = (arc[5], arc[6]);
    if rx == 0.0 || ry == 0.0 || to == from {
        return vec![[from, from, to, to]];
    }
    // `AffineTransform` works in double precision and maps to floats.
    let rotate = |p: (f64, f64), deg: f64| {
        let (s, c) = deg.to_radians().sin_cos();
        (c * p.0 - s * p.1, s * p.0 + c * p.1)
    };
    let mid = ((from.0 - to.0) * 0.5, (from.1 - to.1) * 0.5);
    let m = rotate((f64::from(mid.0), f64::from(mid.1)), -angle);
    let m = (m.0 as f32, m.1 as f32);
    let radii_scale = m.0 * m.0 / (rx * rx) + m.1 * m.1 / (ry * ry);
    if radii_scale > 1.0 {
        rx *= radii_scale.sqrt();
        ry *= radii_scale.sqrt();
    }
    let to_unit = |p: (f32, f32)| {
        let r = rotate((f64::from(p.0), f64::from(p.1)), -angle);
        (
            (r.0 * f64::from(1.0 / rx)) as f32,
            (r.1 * f64::from(1.0 / ry)) as f32,
        )
    };
    let (p1, p2) = (to_unit(from), to_unit(to));
    let mut delta = (p2.0 - p1.0, p2.1 - p1.1);
    let d = delta.0 * delta.0 + delta.1 * delta.1;
    let mut scale_factor = (1.0 / d - 0.25).max(0.0).sqrt();
    if sweep == large {
        scale_factor = -scale_factor;
    }
    delta = (delta.0 * scale_factor, delta.1 * scale_factor);
    let center = ((p1.0 + p2.0) * 0.5 - delta.1, (p1.1 + p2.1) * 0.5 + delta.0);
    let theta1 = (p1.1 - center.1).browser_atan2(p1.0 - center.0);
    let theta2 = (p2.1 - center.1).browser_atan2(p2.0 - center.0);
    let mut theta_arc = theta2 - theta1;
    let two_pi = 2.0 * std::f32::consts::PI;
    if theta_arc < 0.0 && sweep {
        theta_arc += two_pi;
    } else if theta_arc > 0.0 && !sweep {
        theta_arc -= two_pi;
    }
    let from_unit = |p: (f32, f32)| {
        let r = rotate(
            (
                f64::from(p.0) * f64::from(rx),
                f64::from(p.1) * f64::from(ry),
            ),
            angle,
        );
        (r.0 as f32, r.1 as f32)
    };
    let segments = (theta_arc / (std::f32::consts::FRAC_PI_2 + 0.001))
        .abs()
        .ceil() as usize;
    let mut start = from;
    let mut out = Vec::with_capacity(segments);
    for i in 0..segments {
        let start_theta = theta1 + i as f32 * theta_arc / segments as f32;
        let end_theta = theta1 + (i + 1) as f32 * theta_arc / segments as f32;
        let t = (8.0 / 6.0f32) * (0.25 * (end_theta - start_theta)).browser_tan();
        if !t.is_finite() {
            break;
        }
        let (ss, cs) = (start_theta.browser_sin(), start_theta.browser_cos());
        let (se, ce) = (end_theta.browser_sin(), end_theta.browser_cos());
        let c1 = (cs - t * ss + center.0, ss + t * cs + center.1);
        let target = (ce + center.0, se + center.1);
        let c2 = (target.0 + t * se, target.1 - t * ce);
        let end = from_unit(target);
        out.push([start, from_unit(c1), from_unit(c2), end]);
        start = end;
    }
    out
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

fn dash_array(len: f64, dashed: bool) -> String {
    if dashed {
        let pairs = (len / 4.0).floor().max(0.0) as usize;
        format!("0 0 {} 0", vec!["2 2"; pairs].join(" "))
    } else {
        format!("0 0 {} 0", js_num(len))
    }
}

/// The node's `classDef` and `style` declarations, in Mermaid's
/// `compileStyles` order: a later value replaces an earlier one in place.
fn ordered_styles(
    classes: &[String],
    own: &[String],
    defs: &BTreeMap<String, Vec<String>>,
) -> Vec<(String, String)> {
    let mut compiled: Vec<String> = Vec::new();
    for class in classes {
        if let Some(styles) = defs.get(class) {
            let text: Vec<_> = styles.iter().filter(|s| s.contains("color")).collect();
            compiled.extend(styles.iter().map(|s| s.trim().to_string()));
            compiled.extend(
                text.iter()
                    .map(|s| s.replacen("fill", "bgFill", 1).trim().to_string()),
            );
        }
    }
    compiled.extend(own.iter().cloned());
    let mut out: Vec<(String, String)> = Vec::new();
    for s in compiled {
        let mut parts = s.split(':');
        let key = parts.next().unwrap_or_default().trim().to_string();
        let value = parts.next().unwrap_or_default().trim().to_string();
        if safe_css_value(&value).is_none() {
            continue;
        }
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => out.push((key, value)),
        }
    }
    out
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

/// `styles2String`: (label styles, node styles).
fn split_styles(styles: &[(String, String)]) -> (String, String) {
    let mut label = Vec::new();
    let mut node = Vec::new();
    for (k, v) in styles {
        let item = format!("{k}:{v} !important");
        if is_label_style(k) {
            label.push(item);
        } else {
            node.push(item);
        }
    }
    (label.join(";"), node.join(";"))
}

/// The label's `<div>`: with label styles, they come first, as the browser
/// serializes them, and the span repeats them.
fn write_label_div(
    out: &mut String,
    styles: &[(String, String)],
    label_style: &str,
    layout: &str,
    extra: String,
    span_class: &str,
    html: &str,
) {
    if label_style.is_empty() {
        let _ = write!(
            out,
            r#"<div xmlns="http://www.w3.org/1999/xhtml" style="{layout}{extra}"><span class="{span_class}">{html}</span></div>"#
        );
        return;
    }
    let mut css = String::new();
    for (k, v) in styles.iter().filter(|(k, _)| is_label_style(k)) {
        let v = if v.starts_with('#') {
            normalize_color(v).unwrap_or_else(|| v.clone())
        } else {
            v.clone()
        };
        let _ = write!(css, "{k}: {v} !important; ");
    }
    let _ = write!(
        out,
        r#"<div style="{}{layout}{extra}" xmlns="http://www.w3.org/1999/xhtml"><span style="{}" class="{span_class}">{html}</span></div>"#,
        esc(&css),
        esc(label_style)
    );
}

/// Which copy of an entity a node group draws.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BoxMode {
    Classic,
    /// The plain copy under a hand-drawn entity, filled with the background.
    Background,
    HandDrawn,
}

/// `UnionEvenIfEmpty` into a container's box.
fn unite(bounds: &mut Option<rough::RectF>, r: rough::RectF) {
    *bounds = Some(match *bounds {
        Some(b) => b.union(r),
        None => r,
    });
}

/// A box moved by a `translate`, as Chromium maps it: its corners, in
/// double precision from the single precision translation, bound again.
fn translated(r: rough::RectF, tx: f64, ty: f64) -> rough::RectF {
    // Blink parses the attribute's numbers in single precision, digit by
    // digit, which can miss the nearest float.
    let parse = |v: f64| {
        f64::from(crate::flowchart::path_length::blink_number_bytes(
            js_num(v).as_bytes(),
        ))
    };
    let (tx, ty) = (parse(tx), parse(ty));
    rough::RectF::from_bounds(
        (f64::from(r.x) + tx) as f32,
        (f64::from(r.y) + ty) as f32,
        (f64::from(r.x + r.w) + tx) as f32,
        (f64::from(r.y + r.h) + ty) as f32,
    )
}

/// A label `<g>` at `translate(tx, ty)` around a `<foreignObject>` of the
/// given size, which counts only when not empty.
fn unite_label(bounds: &mut Option<rough::RectF>, tx: f64, ty: f64, w: f64, h: f64) {
    if w > 0.0 && h > 0.0 {
        let r = rough::RectF::from_f64((0.0, 0.0, w, h));
        unite(bounds, translated(r, tx, ty));
    }
}

/// Adds a node's rough outlines, translated to its center, to `bounds`.
fn push_bounds(bounds: &mut Option<rough::RectF>, center: Point, local: Option<rough::RectF>) {
    let Some(r) = local else { return };
    let r = rough::RectF {
        x: center.x as f32 + r.x,
        y: center.y as f32 + r.y,
        ..r
    };
    *bounds = Some(match *bounds {
        Some(b) => b.union(r),
        None => r,
    });
}

/// The box of an entity without attributes (`drawRect`): a `<rect>`, or a
/// rough.js rectangle under the hand-drawn look.
#[allow(clippy::too_many_arguments)]
fn write_rect_container(
    out: &mut String,
    mode: BoxMode,
    rect: &Rect,
    node_style: &str,
    group_style: &str,
    hd: Option<&rough::Options>,
    (fill, stroke): (&str, &str),
    bounds: &mut Option<rough::RectF>,
) {
    if let (BoxMode::HandDrawn, Some(options)) = (mode, hd) {
        let shape = rough::rectangle(-rect.w / 2.0, -rect.h / 2.0, rect.w, rect.h, options);
        *bounds = shape.bbox().map(rough::RectF::from_f64);
        let _ = write!(
            out,
            r#"<g class="basic label-container" style="{}">"#,
            esc(group_style)
        );
        write_rough_sets(out, &shape, Some(fill), stroke, "", &|_: &mut String| {});
        out.push_str("</g>");
        return;
    }
    unite(
        bounds,
        rough::RectF::from_f64((-rect.w / 2.0, -rect.h / 2.0, rect.w, rect.h)),
    );
    let _ = write!(
        out,
        r#"<rect class="basic label-container" style="{}" x="{}" y="{}" width="{}" height="{}"></rect>"#,
        esc(node_style),
        js_num(-rect.w / 2.0),
        js_num(-rect.h / 2.0),
        js_num(rect.w),
        js_num(rect.h),
    );
}

/// An entity with attributes: Mermaid's `erBox`. With a `handDrawnSeed`,
/// its outlines come from the rough.js port, as Mermaid draws them; without
/// one, rough.js draws its control points at random, so they are fixed here.
#[allow(clippy::too_many_arguments)]
fn write_entity_box(
    out: &mut String,
    entity: &EntityBox,
    vars: &ThemeVars,
    group_style: &str,
    node_style: &str,
    label_style: &str,
    rough: Option<&rough::Options>,
    background: Option<&str>,
    colors: Option<(&str, &str)>,
    bounds: &mut Option<rough::RectF>,
) {
    let (w, h) = (entity.width, entity.height);
    let (x, y) = (-w / 2.0, -h / 2.0);
    // The background copy fills with the theme background and draws no
    // outline, except around its rows.
    let main_bkg = match (background, colors) {
        (Some(bg), _) => bg.to_string(),
        (None, Some((fill, _))) => fill.to_string(),
        (None, None) => vars.s("mainBkg"),
    };
    let border = vars.s("nodeBorder");
    // The outline and dividers take the entity's own stroke; the rows keep
    // the theme's.
    let outline_color = colors.map_or_else(|| border.clone(), |(_, s)| s.to_string());
    let path_style = |out: &mut String| {
        if !node_style.is_empty() {
            let _ = write!(out, r#" style="{}""#, esc(node_style));
        }
    };
    let bounds = std::cell::RefCell::new(bounds);
    let add_bounds = |shape: &rough::Drawable| {
        if let Some(b) = shape.bbox() {
            unite(&mut bounds.borrow_mut(), rough::RectF::from_f64(b));
        }
    };
    let rect = |out: &mut String,
                x: f64,
                y: f64,
                w: f64,
                h: f64,
                fill: Option<String>,
                outline: Option<&str>| {
        if let Some(options) = rough {
            let mut options = options.clone();
            options.fill = fill.is_some();
            options.stroke = outline.is_some();
            let shape = rough::rectangle(x, y, w, h, &options);
            add_bounds(&shape);
            write_rough_sets(
                out,
                &shape,
                fill.as_deref(),
                outline.unwrap_or_default(),
                "",
                &path_style,
            );
            return;
        }
        if let Some(fill) = fill {
            let _ = write!(
                out,
                r#"<path d="M{} {} L{} {} L{} {} L{} {}" stroke="none" stroke-width="0" fill="{}""#,
                js_num(x),
                js_num(y),
                js_num(x + w),
                js_num(y),
                js_num(x + w),
                js_num(y + h),
                js_num(x),
                js_num(y + h),
                esc(&fill)
            );
            path_style(out);
            out.push_str("></path>");
        }
        out.push_str(r#"<path d=""#);
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        for k in 0..4 {
            if k > 0 {
                out.push(' ');
            }
            rough_line(out, corners[k], corners[(k + 1) % 4]);
        }
        let _ = write!(
            out,
            r#"" stroke="{}" stroke-width="1.3" fill="none" stroke-dasharray="0 0""#,
            esc(&border)
        );
        path_style(out);
        out.push_str("></path>");
    };
    let _ = write!(
        out,
        r#"<g class="outer-path" style="{}">"#,
        esc(group_style)
    );
    rect(
        out,
        x,
        y,
        w,
        h,
        Some(main_bkg.clone()),
        background.is_none().then_some(outline_color.as_str()),
    );
    out.push_str("</g>");
    let row_fill = |name: &str| {
        let v = vars.get(name);
        (!v.is_nullish()).then(|| v.to_js_string())
    };
    let mut offset = 0.0;
    for (j, (_, row_h)) in entity.rows.iter().enumerate() {
        let even = (j + 1) % 2 == 0 && offset != 0.0;
        let _ = write!(
            out,
            r#"<g style="{}" class="row-rect-{}">"#,
            esc(group_style),
            if even { "even" } else { "odd" }
        );
        rect(
            out,
            x,
            entity.header_height + y + offset,
            w,
            *row_h,
            row_fill(if even { "rowEven" } else { "rowOdd" }),
            Some(&border),
        );
        out.push_str("</g>");
        offset += row_h;
    }
    let text = |out: &mut String, class: &str, tx: f64, ty: f64, label: &Label, raw: &str| {
        match &label.svg {
            // An empty `<text>` still counts.
            Some((_, b)) => unite(
                &mut bounds.borrow_mut(),
                translated(rough::RectF::from_f64((b.x, b.y, b.w, b.h)), tx, ty),
            ),
            None => unite_label(&mut bounds.borrow_mut(), tx, ty, label.width, label.height),
        }
        if let Some((lines, _)) = &label.svg {
            let tspans = if label.flat {
                svg_label::flat_tspans(lines, "row")
            } else {
                svg_label::tspans(lines, false, "row")
            };
            // `addText` moves the `<text>` out of `createText`'s group.
            let mut style = String::new();
            escape_attr(
                &crate::flowchart::neo::node_text_style(label_style),
                &mut style,
            );
            let _ = write!(
                out,
                r#"<g class="label {class}" transform="translate({}, {})" style="{}"><g><rect class="background" style="stroke: none"></rect></g><text y="-10.1" style="{style}">{}</text></g>"#,
                js_num(tx),
                js_num(ty),
                esc(label_style),
                tspans
            );
            return;
        }
        let _ = write!(
            out,
            r#"<g class="label {class}" transform="translate({}, {})" style="{}"><foreignObject width="{}" height="{}">"#,
            js_num(tx),
            js_num(ty),
            esc(label_style),
            js_num(label.width),
            js_num(label.height)
        );
        let max = calculate_text_width(raw, 16.0) + 100.0;
        let _ = write!(
            out,
            r#"<div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5; max-width: {}px; text-align: start;">"#,
            js_num(max),
        );
        if label.bare {
            out.push_str(&label.html);
        } else {
            let _ = write!(out, r#"<span class="nodeLabel">{}</span>"#, label.html());
        }
        out.push_str("</div></foreignObject></g>");
    };
    text(
        out,
        "name",
        -entity.name.width / 2.0,
        y + entity.text_padding / 2.0,
        &entity.name,
        &entity.name_text,
    );
    let [tw, nw, kw, _] = entity.columns;
    let mut offset = 0.0;
    for (j, (row, row_h)) in entity.rows.iter().enumerate() {
        let ty = offset + y + entity.header_height + entity.text_padding / 2.0;
        let shifts = [0.0, tw, tw + nw, tw + nw + kw];
        for (k, class) in [
            "attribute-type",
            "attribute-name",
            "attribute-keys",
            "attribute-comment",
        ]
        .iter()
        .enumerate()
        {
            text(
                out,
                class,
                x + entity.label_padding / 2.0 + shifts[k],
                ty,
                &row[k],
                &entity.raw_rows[j][k],
            );
        }
        offset += row_h;
    }
    let divider = |out: &mut String, x1: f64, y1: f64, x2: f64, y2: f64| {
        const T: f64 = 0.0001;
        let pts = if x1 == x2 {
            [
                (x1 - T / 2.0, y1),
                (x1 + T / 2.0, y1),
                (x2 + T / 2.0, y2),
                (x2 - T / 2.0, y2),
            ]
        } else {
            [
                (x1, y1 - T / 2.0),
                (x1, y1 + T / 2.0),
                (x2, y2 + T / 2.0),
                (x2, y2 - T / 2.0),
            ]
        };
        if let Some(options) = rough {
            let points: Vec<rough::Point> = pts.iter().map(|&(x, y)| [x, y]).collect();
            let mut options = options.clone();
            options.stroke = background.is_none();
            let shape = rough::polygon(&points, &options);
            add_bounds(&shape);
            out.push_str(r#"<g class="divider">"#);
            write_rough_sets(
                out,
                &shape,
                Some(&main_bkg),
                &outline_color,
                r#" fill-rule="evenodd""#,
                &path_style,
            );
            out.push_str("</g>");
            return;
        }
        let _ = write!(
            out,
            r#"<g class="divider"><path d="M{} {} L{} {} L{} {} L{} {}" stroke="none" stroke-width="0" fill="{}" fill-rule="evenodd""#,
            js_num(pts[0].0),
            js_num(pts[0].1),
            js_num(pts[1].0),
            js_num(pts[1].1),
            js_num(pts[2].0),
            js_num(pts[2].1),
            js_num(pts[3].0),
            js_num(pts[3].1),
            esc(&main_bkg)
        );
        path_style(out);
        out.push_str(r#"></path><path d=""#);
        for k in 0..4 {
            if k > 0 {
                out.push(' ');
            }
            rough_line(out, pts[k], pts[(k + 1) % 4]);
        }
        let _ = write!(
            out,
            r#"" stroke="{}" stroke-width="1.3" fill="none" stroke-dasharray="0 0""#,
            esc(&border)
        );
        path_style(out);
        out.push_str("></path></g>");
    };
    let top = entity.header_height + y;
    divider(out, x, top, w + x, top);
    divider(out, tw + x, top, tw + x, h + y);
    if kw > 0.0 {
        divider(out, tw + nw + x, top, tw + nw + x, h + y);
    }
    if entity.columns[3] > 0.0 {
        divider(out, tw + nw + kw + x, top, tw + nw + kw + x, h + y);
    }
    divider(out, x, top, w + x, top);
}

/// The sets of a rough.js shape as `erBox` writes them: the fill (hachure
/// strokes in the hand-drawn look), then the outline.
fn write_rough_sets(
    out: &mut String,
    shape: &rough::Drawable,
    fill: Option<&str>,
    border: &str,
    fill_extra: &str,
    path_style: &dyn Fn(&mut String),
) {
    for set in &shape.sets {
        let d = set.to_path();
        match set.kind {
            rough::SetKind::FillPath => {
                let _ = write!(
                    out,
                    r#"<path d="{d}" stroke="none" stroke-width="0" fill="{}"{fill_extra}"#,
                    esc(fill.unwrap_or_default())
                );
                path_style(out);
                out.push_str("></path>");
            }
            rough::SetKind::FillSketch => {
                let _ = write!(
                    out,
                    r#"<path d="{d}" stroke="{}" stroke-width="1.5" fill="none" stroke-dasharray="0 0""#,
                    esc(fill.unwrap_or_default())
                );
                path_style(out);
                out.push_str("></path>");
            }
            rough::SetKind::Path => {
                let _ = write!(
                    out,
                    r#"<path d="{d}" stroke="{}" stroke-width="1.3" fill="none" stroke-dasharray="0 0""#,
                    esc(border)
                );
                path_style(out);
                out.push_str("></path>");
            }
        }
    }
}

/// A straight line as rough.js draws it with no roughness: two cubic
/// strokes with control points along the line.
fn rough_line(out: &mut String, a: (f64, f64), b: (f64, f64)) {
    for (k, t) in [0.25, 0.32].into_iter().enumerate() {
        if k > 0 {
            out.push(' ');
        }
        let _ = write!(
            out,
            "M{} {} C{} {}, {} {}, {} {}",
            js_num(a.0),
            js_num(a.1),
            js_num(a.0 + (b.0 - a.0) * t),
            js_num(a.1 + (b.1 - a.1) * t),
            js_num(a.0 + (b.0 - a.0) * 2.0 * t),
            js_num(a.1 + (b.1 - a.1) * 2.0 * t),
            js_num(b.0),
            js_num(b.1)
        );
    }
}

fn marker_name(c: Cardinality) -> Option<&'static str> {
    Some(match c {
        Cardinality::ExactlyOne => "onlyOne",
        Cardinality::ZeroOrOne => "zeroOrOne",
        Cardinality::OneOrMore => "oneOrMore",
        Cardinality::ZeroOrMore => "zeroOrMore",
        Cardinality::Parent => return None,
    })
}

/// Number of `data-color-id` slots: the length of `borderColorArray` in the
/// color themes, else none.
fn color_slots(vars: &ThemeVars) -> usize {
    if !matches!(vars.name.as_str(), "redux-color" | "redux-dark-color") {
        return 0;
    }
    match vars.get("borderColorArray") {
        V::Arr(a) => a.len(),
        _ => 0,
    }
}

/// Mermaid's ER `getStyles`.
const STYLES: &str = r#"
    ${genColor(options)}
  .entityBox {
    fill: ${options.mainBkg};
    stroke: ${options.nodeBorder};
  }

  .relationshipLabelBox {
    fill: ${options.tertiaryColor};
    opacity: 0.7;
    background-color: ${options.tertiaryColor};
      rect {
        opacity: 0.5;
      }
  }

  .labelBkg {
    background-color: ${COLOR_THEMES.has(theme) && erEdgeLabelBackground ? erEdgeLabelBackground : fade(options.tertiaryColor, 0.5)};
  }

  .edgeLabel {
    background-color: ${COLOR_THEMES.has(theme) && erEdgeLabelBackground ? erEdgeLabelBackground : options.edgeLabelBackground};
  }
  .edgeLabel .label rect {
    fill: ${COLOR_THEMES.has(theme) && erEdgeLabelBackground ? erEdgeLabelBackground : options.edgeLabelBackground};
  }
  .edgeLabel .label text {
    fill: ${options.textColor};
  }

  .edgeLabel .label {
    fill: ${options.nodeBorder};
    font-size: 14px;
  }

  .label {
    font-family: ${options.fontFamily};
    color: ${options.nodeTextColor || options.textColor};
  }

  .edge-pattern-dashed {
    stroke-dasharray: 8,8;
  }

  .node rect,
  .node circle,
  .node ellipse,
  .node polygon
  {
    fill: ${options.mainBkg};
    stroke: ${options.nodeBorder};
    stroke-width: ${look === 'neo' ? strokeWidth : '1px'};
  }

  .relationshipLine {
    stroke: ${options.lineColor};
    stroke-width: ${look === 'neo' ? strokeWidth : '1px'};
    fill: none;
  }

  .marker {
    fill: none !important;
    stroke: ${options.lineColor} !important;
    stroke-width: 1;
  }
  [data-look=neo].labelBkg {
    background-color: ${fade(options.tertiaryColor, 0.5)};
  }

  .cluster rect {
    fill: ${options.clusterBkg ?? options.mainBkg};
    stroke: ${options.clusterBorder ?? options.nodeBorder};
    stroke-width: 1px;
  }

  .cluster text {
    fill: ${options.titleColor ?? options.textColor};
  }

  .cluster-label text {
    fill: ${options.titleColor ?? options.textColor};
  }
"#;

fn er_styles(o: &StyleOptions) -> String {
    let t = o.theme;
    let fade = |name: &str| {
        let c = t.s(name);
        color::rgba(
            color::channel(&c, 'r'),
            color::channel(&c, 'g'),
            color::channel(&c, 'b'),
            0.5,
        )
    };
    let or = |a: &str, b: &str, nullish: bool| {
        let v = t.get(a);
        if (nullish && !v.is_nullish()) || (!nullish && v.truthy()) {
            v.to_js_string()
        } else {
            t.s(b)
        }
    };
    let color_theme = matches!(t.name.as_str(), "redux-color" | "redux-dark-color");
    let label_bg = t.get("erEdgeLabelBackground");
    let er_bg = color_theme && label_bg.truthy();
    fill(STYLES, o, &mut |expr| {
        match expr {
        "genColor(options)" => gen_color(o),
        "COLOR_THEMES.has(theme) && erEdgeLabelBackground ? erEdgeLabelBackground : fade(options.tertiaryColor, 0.5)" => {
            if er_bg {
                label_bg.to_js_string()
            } else {
                fade("tertiaryColor")
            }
        }
        "COLOR_THEMES.has(theme) && erEdgeLabelBackground ? erEdgeLabelBackground : options.edgeLabelBackground" => {
            if er_bg {
                label_bg.to_js_string()
            } else {
                t.s("edgeLabelBackground")
            }
        }
        "options.nodeTextColor || options.textColor" => or("nodeTextColor", "textColor", false),
        "look === 'neo' ? strokeWidth : '1px'" => {
            if o.look == "neo" {
                t.s("strokeWidth")
            } else {
                "1px".into()
            }
        }
        "fade(options.tertiaryColor, 0.5)" => fade("tertiaryColor"),
        "options.clusterBkg ?? options.mainBkg" => or("clusterBkg", "mainBkg", true),
        "options.clusterBorder ?? options.nodeBorder" => or("clusterBorder", "nodeBorder", true),
        "options.titleColor ?? options.textColor" => or("titleColor", "textColor", true),
        e => panic!("unhandled er style expression {e}"),
    }
    })
}

/// `genColor`: one rule pair per palette slot in the color themes.
fn gen_color(o: &StyleOptions) -> String {
    let t = o.theme;
    let slots = color_slots(t);
    let look = if !o.look.is_empty()
        && o.look
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        o.look
    } else {
        "classic"
    };
    let bkg = match t.get("bkgColorArray") {
        V::Arr(a) => a.to_vec(),
        _ => Vec::new(),
    };
    let border = t.get("borderColorArray");
    let mut out = String::new();
    for i in 0..slots {
        let fill = if bkg.is_empty() {
            String::new()
        } else {
            format!("fill: {};", bkg[i % bkg.len()].to_js_string())
        };
        let b = border.get(&i.to_string()).to_js_string();
        let _ = write!(
            out,
            "\n\n    [data-look=\"{look}\"][data-color-id=\"color-{i}\"].node path {{\n    stroke: {b};\n    {fill}\n    }}\n\n    [data-look=\"{look}\"][data-color-id=\"color-{i}\"].node  rect {{\n    stroke: {b};\n    {fill}\n     }}\n    "
        );
    }
    out
}

/// The ER markers, in `insertMarkers` order: neo ones with the theme's
/// stroke width and `mainBkg` circles, classic ones without.
fn write_markers(out: &mut String, id: &str, neo: bool, stroke: &str, vars: &ThemeVars) {
    let id = esc(id);
    let bkg = vars.get("mainBkg");
    let bkg = if bkg.is_nullish() {
        "white".to_string()
    } else {
        esc(&bkg.to_js_string())
    };
    let sw = esc(stroke);
    let m = |out: &mut String,
             kind: &str,
             side: &str,
             x: u32,
             y: u32,
             w: u32,
             h: u32,
             units_first: bool| {
        let _ = write!(
            out,
            r#"<defs><marker id="{id}_er-{kind}{side}" class="marker {kind} er" refX="{x}" refY="{y}" markerWidth="{w}" markerHeight="{h}""#
        );
        if neo {
            if units_first {
                out.push_str(r#" markerUnits="userSpaceOnUse" orient="auto">"#);
            } else {
                out.push_str(r#" orient="auto" markerUnits="userSpaceOnUse">"#);
            }
        } else {
            out.push_str(r#" orient="auto">"#);
        }
    };
    let path = |out: &mut String, d: &str| {
        if neo {
            let _ = write!(out, r#"<path d="{d}" stroke-width="{sw}"></path>"#);
        } else {
            let _ = write!(out, r#"<path d="{d}"></path>"#);
        }
    };
    let close = "</marker></defs>";
    // onlyOne
    m(out, "onlyOne", "Start", 0, 9, 18, 18, false);
    path(out, "M9,0 L9,18 M15,0 L15,18");
    out.push_str(close);
    m(out, "onlyOne", "End", 18, 9, 18, 18, false);
    path(out, "M3,0 L3,18 M9,0 L9,18");
    out.push_str(close);
    // zeroOrOne
    for (side, x, cx, d, units_first) in [
        ("Start", 0, 21, "M9,0 L9,18", false),
        ("End", 30, 9, "M21,0 L21,18", true),
    ] {
        m(out, "zeroOrOne", side, x, 9, 30, 18, units_first);
        if neo {
            let _ = write!(
                out,
                r#"<circle fill="{bkg}" cx="{cx}" cy="9" stroke-width="{sw}" r="6"></circle>"#
            );
        } else {
            let _ = write!(
                out,
                r#"<circle fill="white" cx="{cx}" cy="9" r="6"></circle>"#
            );
        }
        path(out, d);
        out.push_str(close);
    }
    // oneOrMore
    m(out, "oneOrMore", "Start", 18, 18, 45, 36, false);
    path(out, "M0,18 Q 18,0 36,18 Q 18,36 0,18 M42,9 L42,27");
    out.push_str(close);
    m(out, "oneOrMore", "End", 27, 18, 45, 36, true);
    path(out, "M3,9 L3,27 M9,18 Q27,0 45,18 Q27,36 9,18");
    out.push_str(close);
    // zeroOrMore
    for (side, x, cx, ncx, d, units_first) in [
        (
            "Start",
            18,
            "45.5",
            "48",
            "M0,18 Q18,0 36,18 Q18,36 0,18",
            true,
        ),
        (
            "End",
            39,
            "11",
            "9",
            "M21,18 Q39,0 57,18 Q39,36 21,18",
            false,
        ),
    ] {
        m(out, "zeroOrMore", side, x, 18, 57, 36, units_first);
        if neo {
            let _ = write!(
                out,
                r#"<circle fill="{bkg}" cx="{cx}" cy="18" r="6" stroke-width="{sw}"></circle>"#
            );
        } else {
            let _ = write!(
                out,
                r#"<circle fill="white" cx="{ncx}" cy="18" r="6"></circle>"#
            );
        }
        path(out, d);
        out.push_str(close);
    }
}

/// d3's `curveLinear` path through the points.
fn linear_path(points: &[Point]) -> String {
    let mut d = String::new();
    for (i, p) in points.iter().enumerate() {
        let _ = write!(
            d,
            "{}{},{}",
            if i == 0 { 'M' } else { 'L' },
            js_num(p.x),
            js_num(p.y)
        );
    }
    d
}

/// A bounding box grown element by element, as `getBBox()` unions them.
#[derive(Clone, Copy)]
struct BBox {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Default for BBox {
    fn default() -> Self {
        Self {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }
}

impl BBox {
    fn add_point(&mut self, x: f64, y: f64) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }

    fn add_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.add_point(x, y);
        self.add_point(x + w, y + h);
    }

    fn bounds(&self) -> (f64, f64, f64, f64) {
        if self.x0 > self.x1 {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            (self.x0, self.y0, self.x1, self.y1)
        }
    }
}

/// Grows `bbox` by the path's geometry: its `M`/`L` points, its quadratic
/// curves (with their extrema) and the ends of its arcs.
fn path_bbox(d: &str, bbox: &mut BBox) {
    let mut cmd = 'M';
    let mut nums: Vec<f64> = Vec::new();
    let mut cur = (0.0, 0.0);
    let flush = |cmd: char, nums: &mut Vec<f64>, cur: &mut (f64, f64), bbox: &mut BBox| {
        match cmd {
            'M' | 'L' => {
                for p in nums.chunks_exact(2) {
                    *cur = (p[0], p[1]);
                    bbox.add_point(p[0], p[1]);
                }
            }
            'Q' => {
                for q in nums.chunks_exact(4) {
                    let (p0, c, p2) = (*cur, (q[0], q[1]), (q[2], q[3]));
                    bbox.add_point(p2.0, p2.1);
                    for axis in 0..2 {
                        let pick = |p: (f64, f64)| if axis == 0 { p.0 } else { p.1 };
                        let (a, b, e) = (pick(p0), pick(c), pick(p2));
                        let den = a - 2.0 * b + e;
                        if den.abs() > 1e-12 {
                            let t = (a - b) / den;
                            if t > 0.0 && t < 1.0 {
                                let f = |u: f64, v: f64, w: f64| {
                                    (1.0 - t) * (1.0 - t) * u + 2.0 * (1.0 - t) * t * v + t * t * w
                                };
                                bbox.add_point(f(p0.0, c.0, p2.0), f(p0.1, c.1, p2.1));
                            }
                        }
                    }
                    *cur = p2;
                }
            }
            'A' => {
                for a in nums.chunks_exact(7) {
                    *cur = (a[5], a[6]);
                    bbox.add_point(a[5], a[6]);
                }
            }
            _ => {}
        }
        nums.clear();
    };
    let mut token = String::new();
    for ch in d.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_alphabetic() && ch != 'e' {
            if let Ok(n) = token.parse() {
                nums.push(n);
            }
            token.clear();
            flush(cmd, &mut nums, &mut cur, bbox);
            cmd = ch;
        } else if ch == ','
            || ch.is_whitespace()
            || (ch == '-' && !token.is_empty() && !token.ends_with('e'))
        {
            if let Ok(n) = token.parse() {
                nums.push(n);
            }
            token.clear();
            if ch == '-' {
                token.push(ch);
            }
        } else {
            token.push(ch);
        }
    }
    flush(cmd, &mut nums, &mut cur, bbox);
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
                SvgFont::Arial => arial_bbox_width(line, size),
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
