//! State diagram rendering: text measuring, then layout and emission.

use super::elk_layout;
use super::geometry::{self, LayoutSettings, NodeText, Text};
use super::{State, StateKind};
use crate::config::Value;
use crate::source::decode_entity_markers;
use crate::text::{arial_width, layout_units, split_breaks, trebuchet_width, FontStyle};
use crate::theme::Theme;
use crate::RenderOptions;

/// Width of one Courier glyph (Liberation Mono's advance), in ems.
const MONO_ADVANCE: f64 = 1229.0 / 2048.0;

/// Renders a native state diagram as a standalone SVG.
pub fn render(chart: &State, options: &RenderOptions) -> String {
    let get = |key| chart.config.lookup("state", key);
    let number = |key, default| {
        get(key)
            .and_then(Value::as_f64)
            .filter(|n| (0.0..=10_000.0).contains(n))
            .unwrap_or(default)
    };
    let theme = Theme::resolve(&chart.config, "state");
    let font = theme.s("fontFamily");
    let font_size = theme
        .s("fontSize")
        .trim_end_matches("px")
        .parse::<f64>()
        .ok()
        .filter(|s| (1.0..=200.0).contains(s))
        .unwrap_or(14.0);
    let line_height = font_size * 1.5;
    let wrapping_width = number("wrappingWidth", 120.0).max(1.0);
    let min_width = number("minNodeWidth", 120.0);
    let pad = number("padding", 8.0);
    let padding = pad.max(1.0);
    let family = font
        .split(',')
        .next()
        .unwrap_or_default()
        .trim()
        .trim_matches(['"', '\''])
        .to_ascii_lowercase();
    let text_width = |line: &str| {
        layout_units(match family.as_str() {
            "trebuchet ms" => trebuchet_width(line, font_size),
            f if f.starts_with("courier") => line.chars().count() as f64 * MONO_ADVANCE * font_size,
            _ => arial_width(line, font_size, FontStyle::Regular),
        })
    };
    let elk = elk_layout::uses_elk(chart);
    let text: Vec<_> = chart
        .nodes
        .iter()
        .map(|node| NodeText {
            title: text_box_with(
                node.label(),
                if node.descriptions.len() > 1 || node.kind == StateKind::Composite {
                    400.0
                } else {
                    wrapping_width
                },
                text_width,
                line_height,
                elk,
            ),
            description: text_box(
                &node.descriptions.get(1..).unwrap_or_default().join("\n"),
                400.0,
                text_width,
                line_height,
            ),
            notes: node
                .notes
                .iter()
                .map(|n| text_box(&n.text, 140.0, text_width, line_height))
                .collect(),
        })
        .collect();
    let labels: Vec<_> = chart
        .transitions
        .iter()
        .map(|t| text_box(&t.label, 200.0, text_width, line_height))
        .collect();
    let settings = LayoutSettings {
        node_spacing: number("nodeSpacing", 50.0),
        rank_spacing: number("rankSpacing", 40.0),
        note_gap: number("noteMargin", 10.0) + 64.0,
        note_width: wrapping_width,
        padding,
        min_width,
    };
    if elk {
        let notes: Vec<Vec<Text>> = chart
            .nodes
            .iter()
            .map(|node| {
                node.notes
                    .iter()
                    .map(|n| {
                        let mut t =
                            text_box_with(&n.text, wrapping_width, text_width, line_height, true);
                        // `display: table` at the wrapping width.
                        t.width = if t.lines.len() > t.paragraphs.len() {
                            wrapping_width
                        } else {
                            t.width.max(wrapping_width)
                        };
                        t
                    })
                    .collect()
            })
            .collect();
        let note_titles: Vec<Vec<Text>> = chart
            .nodes
            .iter()
            .map(|node| {
                node.notes
                    .iter()
                    .map(|n| text_box_with(&n.text, f64::INFINITY, text_width, line_height, true))
                    .collect()
            })
            .collect();
        let look = match chart.config.look.as_deref() {
            Some("classic") => "classic",
            Some("handDrawn") => "handDrawn",
            _ => "neo",
        };
        let edge_labels: Vec<elk_layout::EdgeLabel> = chart
            .transitions
            .iter()
            // grid: the labels are `labelRect` helper nodes, wrapped at the
            // nodes' wrapping width.
            .map(|t| {
                let wrap = if chart.config.layout.as_deref() == Some("grid") {
                    120.0
                } else {
                    200.0
                };
                edge_label(&t.label, wrap, text_width, line_height)
            })
            .collect();
        let hd_ctx = super::emit::Ctx {
            theme: &theme,
            look,
            id: &options.id_prefix,
            class_defs: &chart.class_defs,
            seed: chart.config.hand_drawn_seed(),
        };
        let measures = elk_layout::Measures {
            hd: (look == "handDrawn").then_some(&hd_ctx),
            text: &text,
            labels: &edge_labels,
            notes: &notes,
            note_titles: &note_titles,
            settings: &settings,
            look,
        };
        if let Some(laid) = elk_layout::layout(chart, &measures) {
            return super::elk_emit::emit_elk(chart, &text, &edge_labels, &notes, &laid, options);
        }
    }
    let drawing = geometry::draw(chart, &text, &labels, settings);
    super::emit::emit(chart, &text, &labels, &drawing, options)
}

/// A transition label as Mermaid's markdown label measures it: wrapped at
/// `wrap` (200px, 120px as a grid helper node), `<br>` kept inline.
fn edge_label(
    label: &str,
    wrap: f64,
    measure: impl Fn(&str) -> f64,
    line_height: f64,
) -> elk_layout::EdgeLabel {
    if label.is_empty() {
        return elk_layout::EdgeLabel::default();
    }
    let mut segments = Vec::new();
    let (mut lines, mut width, mut wrapped) = (0usize, 0f64, false);
    for segment in split_breaks(label) {
        let clean = literal_markup(segment);
        let b = text_box_with(&clean, wrap, &measure, line_height, true);
        wrapped |= b.lines.len() > b.paragraphs.len();
        lines += b.lines.len().max(1);
        width = width.max(b.width);
        segments.push(clean);
    }
    elk_layout::EdgeLabel {
        segments,
        width: if wrapped { wrap } else { width },
        height: lines as f64 * line_height,
        wrapped,
    }
}

fn text_box(text: &str, wrap: f64, measure: impl Fn(&str) -> f64, line_height: f64) -> Text {
    text_box_with(text, wrap, measure, line_height, false)
}

/// [`text_box`]; with `break_spaces`, lines wrap the way `white-space:
/// break-spaces` does (a space after a word stays on its line and must fit)
/// and empty lines take no height, as in Mermaid's markdown labels.
fn text_box_with(
    text: &str,
    wrap: f64,
    measure: impl Fn(&str) -> f64,
    line_height: f64,
    break_spaces: bool,
) -> Text {
    let mut lines: Vec<String> = Vec::new();
    let mut paragraphs: Vec<String> = Vec::new();
    let mut raw_lines: Vec<String> = Vec::new();
    if !text.is_empty() {
        let clean = literal_markup(text);
        let decoded = decode_entity_markers(&clean);
        for paragraph in split_breaks(&decoded)
            .into_iter()
            .flat_map(|p| p.split('\n'))
        {
            raw_lines.push(paragraph.trim().to_owned());
            let words: Vec<&str> = paragraph.split_whitespace().collect();
            if break_spaces && words.is_empty() {
                continue;
            }
            paragraphs.push(words.join(" "));
            let mut line = String::new();
            for (k, word) in words.iter().enumerate() {
                let candidate = if line.is_empty() {
                    (*word).to_owned()
                } else {
                    format!("{line} {word}")
                };
                let width = if break_spaces && k + 1 < words.len() {
                    measure(&format!("{candidate} "))
                } else {
                    measure(&candidate)
                };
                if !line.is_empty() && width > wrap {
                    lines.push(std::mem::take(&mut line));
                    line.push_str(word);
                } else {
                    line = candidate;
                }
            }
            lines.push(line);
        }
    }
    let width = lines.iter().map(|line| measure(line)).fold(0.0, f64::max);
    Text {
        width,
        height: lines.len() as f64 * line_height,
        lines,
        paragraphs,
        raw_lines,
    }
}

fn literal_markup(text: &str) -> String {
    let mut rest = text;
    let mut out = String::with_capacity(text.len());
    while let Some((before, token)) = rest.split_once('<') {
        out.push_str(before);
        if let Some((tag, after)) = token.split_once('>') {
            let name = tag
                .split_ascii_whitespace()
                .next()
                .unwrap_or_default()
                .trim_matches('/');
            if name.eq_ignore_ascii_case("br") {
                out.push('\n');
                rest = after;
                continue;
            }
            if [
                "b", "strong", "i", "em", "code", "span", "p", "div", "del", "s",
            ]
            .iter()
            .any(|named| name.eq_ignore_ascii_case(named))
            {
                rest = after;
                continue;
            }
        }
        out.push('<');
        rest = token;
    }
    out.push_str(rest);
    out
}
