//! The sankey custom layout. Ports `src/layout/{layout,metrics,types}.ts` and `src/config.ts` of
//! `@mermaid-js/diagram-sankey`.

// JavaScript comparisons: a NaN compares false, so `!(a < b)` is not `a >= b`.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::d3::{d3_sankey, Align, Options};
use super::SankeyModel;
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::{check_css_color, js_trim};
use crate::v13::core::svg::{escape::js_round, js_number};
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::diagrams::chart_kit::js_number_of;
use crate::v13::shared::layout::Rect;

const VALUE_PADDING: f64 = 15.0;
const LABEL_GAP: f64 = 6.0;
pub(super) const FONT_SIZE: f64 = 14.0;
const LABEL_SHIFT_EM: f64 = 0.35;
pub(super) const OUTLINE_WIDTH: f64 = 4.0;
const MIN_LINK_WIDTH: f64 = 1.0;
const NORMAL_WEIGHT: f64 = 400.0;

const TABLEAU10: [&str; 10] = [
    "#4e79a7", "#f28e2c", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7",
    "#9c755f", "#bab0ab",
];

/// `LinkPaint`.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum LinkPaint {
    Gradient,
    Source,
    Target,
    Colour(String),
}

/// `SankeyLayoutConfig`.
pub(super) struct Config {
    width: f64,
    height: f64,
    node_width: f64,
    node_padding: f64,
    align: Align,
    show_values: bool,
    pub prefix: String,
    pub suffix: String,
    outlined: bool,
    node_colors: Vec<(String, String)>,
    link_color: LinkPaint,
    use_max_width: bool,
}

pub(super) fn config_of(ctx: &RenderContext<'_>) -> Config {
    let c = ctx.config;
    let get = |k: &str| c.at(&format!("sankey.{k}"));
    let length = |k: &str, d: f64| {
        let n = match get(k) {
            Some(Value::Num(n)) => *n,
            Some(Value::Str(s)) if !js_trim(s).is_empty() => js_number_of(s),
            _ => f64::NAN,
        };
        if n.is_finite() && n >= 0.0 {
            n
        } else {
            d
        }
    };
    let boolean = |k: &str, d: bool| match get(k) {
        Some(Value::Bool(b)) => *b,
        _ => d,
    };
    let string = |k: &str| match get(k) {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    };
    let align = match get("nodeAlignment") {
        Some(Value::Str(s)) => match s.as_str() {
            "left" => Align::Left,
            "right" => Align::Right,
            "center" => Align::Center,
            _ => Align::Justify,
        },
        _ => Align::Justify,
    };
    let outlined = matches!(get("labelStyle"), Some(Value::Str(s)) if s == "outlined");
    let link_color = match get("linkColor") {
        Some(Value::Str(s)) => match s.as_str() {
            "gradient" => LinkPaint::Gradient,
            "source" => LinkPaint::Source,
            "target" => LinkPaint::Target,
            other => check_css_color(other)
                .map_or(LinkPaint::Gradient, |c| LinkPaint::Colour(c.to_string())),
        },
        _ => LinkPaint::Gradient,
    };
    let node_colors = match get("nodeColors") {
        Some(Value::Obj(m)) => m
            .iter()
            .filter_map(|(k, v)| match v {
                Value::Str(s) => check_css_color(s).map(|c| (k.to_string(), c.to_string())),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Config {
        width: length("width", 600.0),
        height: length("height", 400.0),
        node_width: length("nodeWidth", 10.0),
        node_padding: length("nodePadding", 12.0),
        align,
        show_values: boolean("showValues", true),
        prefix: string("prefix"),
        suffix: string("suffix"),
        outlined,
        node_colors,
        link_color,
        use_max_width: boolean("useMaxWidth", true),
    }
}

/// `SankeyLabel`.
pub(super) struct Label {
    pub text: MeasuredLabel,
    /// The text of a one-line, one-run, unstyled label.
    pub line: Option<String>,
    pub x: f64,
    pub y: f64,
    pub dy: f64,
    pub end: bool,
    pub bx: Rect,
}

pub(super) struct NodeLayout {
    pub layer: usize,
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub fill: String,
    pub label: Label,
}

pub(super) struct LinkLayout {
    pub stroke_width: f64,
    pub from: (f64, f64),
    pub mx: f64,
    pub to: (f64, f64),
    pub source: usize,
    pub target: usize,
}

pub(super) struct SankeyLayout {
    pub nodes: Vec<NodeLayout>,
    pub links: Vec<LinkLayout>,
    pub outlined: bool,
    pub link_color: LinkPaint,
    pub use_max_width: bool,
    pub bounds: Rect,
}

/// `asText`: markup characters of the value as character references.
fn as_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        if matches!(c, '&' | '<' | '*' | '_' | '`' | '\\' | '~' | '$') {
            out.push_str(&format!("&#{};", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// `layoutSankey`.
pub(super) fn layout(model: &SankeyModel, ctx: &RenderContext<'_>) -> SankeyLayout {
    let config = config_of(ctx);
    let font = FontKey {
        family: ctx.theme.value("fontFamily"),
        size: FONT_SIZE,
        weight: NORMAL_WEIGHT,
    };
    let links: Vec<(usize, usize, f64)> = model
        .links
        .iter()
        .map(|l| (l.source, l.target, l.flow))
        .collect();
    let padding = config.node_padding
        + if config.show_values {
            VALUE_PADDING
        } else {
            0.0
        };
    let graph = d3_sankey(
        model.nodes.len(),
        &links,
        &Options {
            node_width: config.node_width,
            node_padding: padding,
            align: config.align,
            x0: 0.0,
            y0: 0.0,
            x1: config.width,
            y1: config.height,
        },
    );
    let always = matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true)));
    let texts: Vec<MeasuredLabel> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let value = if config.show_values {
                let v = node.value / graph.scale;
                format!(
                    " {}{}{}",
                    config.prefix,
                    js_number(js_round(v * 100.0) / 100.0),
                    config.suffix
                )
            } else {
                String::new()
            };
            let n = &model.nodes[i];
            let written = if n.markdown && n.id.len() >= 2 {
                &n.id[1..n.id.len() - 1]
            } else {
                n.id.as_str()
            };
            let source = label_source(written, n.markdown, always);
            let mut text = source.text;
            text.push_str(&as_text(&value));
            layout_label(
                &text,
                &font,
                f64::INFINITY,
                &ctx.measurer,
                LabelOptions {
                    markup: source.markup,
                    inline: Some(&ctx.inline),
                    ..LabelOptions::default()
                },
            )
        })
        .collect();
    let metrics = ctx.measurer.metrics(&font);
    let (ascent, descent) = (metrics.ascent, metrics.descent);
    // centralLayer
    let mut top = 0.0;
    let mut central = 0usize;
    for node in &graph.nodes {
        if node.value > top {
            top = node.value;
            central = node.layer;
        }
    }
    let dy = if config.show_values {
        0.0
    } else {
        LABEL_SHIFT_EM * FONT_SIZE
    };
    let mut slots = 0usize;
    let nodes: Vec<NodeLayout> = graph
        .nodes
        .iter()
        .zip(texts)
        .enumerate()
        .map(|(i, (node, text))| {
            let id = &model.nodes[i].id;
            let named = config
                .node_colors
                .iter()
                .find(|(k, _)| k == id)
                .map(|(_, c)| c.clone());
            let left = if config.outlined {
                node.layer < central
            } else {
                !(node.x0 < config.width / 2.0)
            };
            let x = if left {
                node.x0 - LABEL_GAP
            } else {
                node.x1 + LABEL_GAP
            };
            let y = (node.y1 + node.y0) / 2.0;
            let width = text.width;
            let (by, bh) = if text.lines.len() > 1 {
                (y - text.height / 2.0, text.height)
            } else {
                (y + dy - ascent, ascent + descent)
            };
            let line =
                (text.lines.len() == 1 && text.lines[0].len() == 1 && text.lines[0][0].is_plain())
                    .then(|| text.lines[0][0].text.clone());
            let fill = named.unwrap_or_else(|| {
                let c = TABLEAU10[slots % TABLEAU10.len()].to_string();
                slots += 1;
                c
            });
            NodeLayout {
                layer: node.layer,
                x0: node.x0,
                x1: node.x1,
                y0: node.y0,
                y1: node.y1,
                fill,
                label: Label {
                    line,
                    x,
                    y,
                    dy,
                    end: left,
                    bx: Rect::new(if left { x - width } else { x }, by, width, bh),
                    text,
                },
            }
        })
        .collect();
    let out: Vec<LinkLayout> = graph
        .links
        .iter()
        .map(|link| {
            let x0 = graph.nodes[link.source].x1;
            let x1 = graph.nodes[link.target].x0;
            LinkLayout {
                stroke_width: MIN_LINK_WIDTH.max(link.width),
                from: (x0, link.y0),
                mx: (x0 + x1) / 2.0,
                to: (x1, link.y1),
                source: link.source,
                target: link.target,
            }
        })
        .collect();
    let halo = if config.outlined {
        OUTLINE_WIDTH / 2.0
    } else {
        0.0
    };
    let mut boxes: Vec<Rect> = Vec::with_capacity(nodes.len() * 2 + out.len());
    for n in &nodes {
        boxes.push(Rect::new(n.x0, n.y0, n.x1 - n.x0, n.y1 - n.y0));
        let b = n.label.bx;
        boxes.push(Rect::new(
            b.x - halo,
            b.y - halo,
            b.width + 2.0 * halo,
            b.height + 2.0 * halo,
        ));
    }
    for l in &out {
        let half = l.stroke_width / 2.0;
        let t = l.from.1.min(l.to.1) - half;
        boxes.push(Rect::new(
            l.from.0.min(l.to.0),
            t,
            (l.to.0 - l.from.0).abs(),
            l.from.1.max(l.to.1) + half - t,
        ));
    }
    SankeyLayout {
        nodes,
        links: out,
        outlined: config.outlined,
        link_color: config.link_color,
        use_max_width: config.use_max_width,
        bounds: union(&boxes),
    }
}

/// `union`: all 0 when there is no box.
fn union(boxes: &[Rect]) -> Rect {
    if boxes.is_empty() {
        return Rect::default();
    }
    let (mut l, mut t, mut r, mut b) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    use crate::v13::diagrams::chart_kit::{js_max, js_min};
    for x in boxes {
        l = js_min(l, x.x);
        t = js_min(t, x.y);
        r = js_max(r, x.x + x.width);
        b = js_max(b, x.y + x.height);
    }
    Rect::new(l, t, r - l, b - t)
}
