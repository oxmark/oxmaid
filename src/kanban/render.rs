use super::{Item, Kanban};
use crate::config::Value;
use crate::svg::{esc, num, safe_css_value};
use crate::text::{split_breaks, svg_text_width, SvgFont};
use crate::RenderOptions;
use std::fmt::Write;

const FONT_SIZE: f64 = 16.0;
const LINE_HEIGHT: f64 = 24.0;
const CARD_SPACING: f64 = 5.0;
const CARD_INSET: f64 = 10.0;
const COLUMN_GAP: f64 = 5.0;
const COLORS: [&str; 10] = [
    "#e8ffb9", "#dcb9ff", "#ffb9ff", "#ffb9dc", "#ffb9b9", "#ffdcb9", "#dcffb9", "#b9ffdc",
    "#b9ffff", "#b9dcff",
];

struct Card<'a> {
    item: &'a Item,
    lines: Vec<String>,
    height: f64,
}

impl<'a> Card<'a> {
    fn new(item: &'a Item, width: f64) -> Self {
        let lines = wrap(&item.label, width);
        let metadata = if item.ticket.is_some() || item.assigned.is_some() {
            LINE_HEIGHT / 2.0
        } else {
            0.0
        };
        Self {
            item,
            height: lines.len() as f64 * LINE_HEIGHT + 2.0 * CARD_INSET + metadata,
            lines,
        }
    }
}

/// Renders a board with section headings, cards, and ticket metadata.
pub fn render(board: &Kanban, options: &RenderOptions) -> String {
    let config = &board.config;
    let number = |scope, key, fallback| {
        config
            .lookup(scope, key)
            .and_then(Value::as_f64)
            .filter(|value| (1.0..=10_000.0).contains(value))
            .unwrap_or(fallback)
    };
    let theme = config
        .raw
        .as_ref()
        .and_then(|raw| raw.get("themeVariables"));
    let color = |key, fallback| {
        theme
            .and_then(|vars| vars.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(fallback)
    };
    let dark = matches!(
        config.theme.as_deref(),
        Some("dark" | "neo-dark" | "redux-dark" | "redux-dark-color")
    );
    let ink = color("textColor", if dark { "#ddd" } else { "#333" });
    let card_fill = color("background", if dark { "#333" } else { "white" });
    let card_stroke = color("nodeBorder", if dark { "#ccc" } else { "#9370db" });
    let font = theme
        .and_then(|vars| vars.get("fontFamily"))
        .and_then(Value::as_str)
        .unwrap_or("\"trebuchet ms\",verdana,arial,sans-serif");
    let column_width = number("kanban", "sectionWidth", 200.0).max(35.0);
    let card_width = column_width - 1.5 * CARD_INSET;
    let padding = number("mindmap", "padding", 10.0);
    let top = -1.5 * column_width;
    let mut heading_height: f64 = 25.0;
    let headings: Vec<_> = board
        .columns
        .iter()
        .map(|column| {
            let lines = wrap(&column.heading.label, column_width);
            heading_height = heading_height.max(lines.len() as f64 * LINE_HEIGHT);
            lines
        })
        .collect();
    let mut sections = String::new();
    let mut items = String::new();
    let mut height: f64 = 0.0;
    let ticket_base = config
        .lookup("kanban", "ticketBaseUrl")
        .and_then(Value::as_str);
    for (index, (column, heading)) in board.columns.iter().zip(headings).enumerate() {
        let x = column_width / 2.0 + index as f64 * (column_width + COLUMN_GAP);
        let center = x + column_width / 2.0;
        let cards: Vec<_> = column
            .cards
            .iter()
            .map(|item| Card::new(item, card_width - CARD_INSET))
            .collect();
        let card_height: f64 = cards.iter().map(|card| card.height + CARD_SPACING).sum();
        let column_height = (card_height + 3.0 * CARD_INSET).max(50.0) + heading_height - 25.0;
        height = height.max(column_height);
        let section_color = if dark {
            "#393939"
        } else {
            COLORS.get(index).copied().unwrap_or("#eee")
        };
        let id = &options.id_prefix;
        let _ = write!(
            sections,
            r#"<g class="cluster section-{}" id="{}-section-{}-{}"><rect x="{}" y="{}" width="{}" height="{}" rx="5" ry="5" fill="{section_color}" stroke="{section_color}"/>"#,
            index + 1,
            esc(id),
            index + 1,
            esc(&column.heading.id),
            num(x),
            num(top),
            num(column_width),
            num(column_height)
        );
        draw_label(
            &mut sections,
            &heading,
            center,
            top + 0.75 * FONT_SIZE,
            "middle",
            ink,
            "cluster-label",
        );
        sections.push_str("</g>");
        let mut y = top + heading_height;
        for (card_index, card) in cards.iter().enumerate() {
            let item = card.item;
            let left = center - card_width / 2.0;
            let class = item.class.as_deref().unwrap_or_default();
            let _ = write!(
                items,
                r#"<g class="node {}" id="{}-card-{}-{}-{}"><rect class="label-container" x="{}" y="{}" width="{}" height="{}" rx="5" ry="5" fill="{}" stroke="{}"/>"#,
                esc(class),
                esc(id),
                index + 1,
                card_index + 1,
                esc(&item.id),
                num(left),
                num(y),
                num(card_width),
                num(card.height),
                esc(card_fill),
                esc(card_stroke)
            );
            let ly = y + CARD_INSET;
            draw_label(
                &mut items,
                &card.lines,
                left + CARD_INSET,
                ly,
                "start",
                ink,
                "label",
            );
            let metadata_y = ly + card.lines.len() as f64 * LINE_HEIGHT;
            if let Some(ticket) = &item.ticket {
                let link = ticket_base
                    .filter(|base| !base.is_empty())
                    .map(|base| base.replacen("#TICKET#", ticket, 1));
                let link = link.as_deref().filter(|link| safe_ticket_link(link));
                if let Some(link) = link {
                    let _ = write!(
                        items,
                        r#"<a class="kanban-ticket-link" href="{}" text-decoration="underline">"#,
                        esc(link)
                    );
                }
                draw_label(
                    &mut items,
                    std::slice::from_ref(ticket),
                    left + CARD_INSET,
                    metadata_y,
                    "start",
                    ink,
                    "ticket",
                );
                if link.is_some() {
                    items.push_str("</a>");
                }
            }
            if let Some(assigned) = &item.assigned {
                draw_label(
                    &mut items,
                    std::slice::from_ref(assigned),
                    left + card_width - CARD_INSET,
                    metadata_y,
                    "end",
                    ink,
                    "assigned",
                );
            }
            let priority = match item.priority.as_deref() {
                Some("Very High") => "red",
                Some("High") => "orange",
                Some("Low") => "blue",
                Some("Very Low") => "lightblue",
                _ => "",
            };
            if !priority.is_empty() {
                let _ = write!(
                    items,
                    r#"<line x1="{x}" y1="{}" x2="{x}" y2="{}" stroke="{priority}" stroke-width="4"/>"#,
                    num(y + 2.0),
                    num(y + card.height - 2.0),
                    x = num(left + 2.0)
                );
            }
            items.push_str("</g>");
            y += card.height + CARD_SPACING;
        }
    }
    let width =
        board.columns.len() as f64 * (column_width + COLUMN_GAP) - COLUMN_GAP + 2.0 * padding;
    let height = height + 2.0 * padding;
    let id = &options.id_prefix;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" id="{}" viewBox="{} {} {} {}" role="graphics-document document" aria-roledescription="kanban" font-family="{}" font-size="16""#,
        esc(id),
        num(column_width / 2.0 - padding),
        num(top - padding),
        num(width.max(1.0)),
        num(height),
        esc(font)
    );
    if config
        .lookup("mindmap", "useMaxWidth")
        .and_then(Value::as_bool)
        != Some(false)
    {
        let _ = write!(
            svg,
            r#" width="100%" style="max-width: {}px;""#,
            num(width.max(1.0))
        );
    } else {
        let _ = write!(
            svg,
            r#" width="{}" height="{}""#,
            num(width.max(1.0)),
            num(height)
        );
    }
    svg.push('>');
    if let Some(title) = &config.title {
        let _ = write!(svg, "<title>{}</title>", esc(title));
    }
    let _ = write!(
        svg,
        r#"<g class="sections">{sections}</g><g class="items">{items}</g></svg>"#
    );
    svg
}

fn draw_label(
    svg: &mut String,
    lines: &[String],
    x: f64,
    y: f64,
    anchor: &str,
    color: &str,
    class: &str,
) {
    let _ = write!(
        svg,
        r#"<text class="{class}" text-anchor="{anchor}" fill="{}">"#,
        esc(color)
    );
    for (index, line) in lines.iter().enumerate() {
        let _ = write!(
            svg,
            r#"<tspan x="{}" y="{}">{}</tspan>"#,
            num(x),
            num(y + index as f64 * LINE_HEIGHT + 0.75 * FONT_SIZE),
            esc(line)
        );
    }
    svg.push_str("</text>");
}

fn wrap(label: &str, limit: f64) -> Vec<String> {
    let label = label.replace('\n', "<br/>");
    let mut lines = Vec::new();
    for paragraph in split_breaks(&label) {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() {
                let candidate = format!("{line} {word}");
                if svg_text_width(&candidate, FONT_SIZE, SvgFont::Arial) > limit {
                    lines.push(std::mem::take(&mut line));
                } else {
                    line = candidate;
                    continue;
                }
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    lines
}

fn safe_ticket_link(link: &str) -> bool {
    let link = link.trim();
    if link.is_empty() || link.chars().any(char::is_control) {
        return false;
    }
    let scheme = link.split(['/', '?', '#']).next().unwrap_or_default();
    !scheme.contains(':')
        || scheme.eq_ignore_ascii_case("http:")
        || scheme.eq_ignore_ascii_case("https:")
}
