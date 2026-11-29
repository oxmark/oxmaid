use super::geometry::{layout, Rect};
use super::theme::palette;
use super::{Node, Treemap};
use crate::config::Value;
use crate::svg::{esc, num, safe_css_value};
use crate::text::{arial_width, trebuchet_width, FontStyle};
use crate::RenderOptions;
use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write;

const HEADER_HEIGHT: f64 = 25.0;

/// Renders weighted, nested treemap rectangles.
pub fn render(chart: &Treemap, options: &RenderOptions) -> String {
    let config = &chart.config;
    let number = |key, default| {
        config
            .lookup("treemap", key)
            .and_then(Value::as_f64)
            .filter(|value| (0.0..=10_000.0).contains(value))
            .unwrap_or(default)
    };
    let flag = |key| {
        config
            .lookup("treemap", key)
            .and_then(Value::as_bool)
            .unwrap_or(true)
    };
    let value_format = config
        .lookup("treemap", "valueFormat")
        .and_then(Value::as_str)
        .unwrap_or(",");
    let width = 10.0 * number("nodeWidth", 100.0);
    let height = 10.0 * number("nodeHeight", 40.0);
    let padding = number("diagramPadding", 8.0);
    let title = chart.title.as_deref().filter(|title| !title.is_empty());
    let title_height = if title.is_some() { 30.0 } else { 0.0 };
    let show_values = flag("showValues");
    let tiles = layout(&chart.nodes, width, height, number("padding", 10.0));
    let mut sections = Vec::new();
    let mut queue = VecDeque::from([0]);
    while let Some(index) = queue.pop_front() {
        if !tiles[index].children.is_empty() {
            sections.push(index);
            queue.extend(tiles[index].children.iter().copied());
        }
    }
    let mut leaves = Vec::new();
    let mut stack = vec![0];
    while let Some(index) = stack.pop() {
        if tiles[index].children.is_empty() {
            leaves.push(index);
        } else {
            stack.extend(tiles[index].children.iter().rev().copied());
        }
    }
    let name = |index: usize| {
        index
            .checked_sub(1)
            .map(|index| chart.nodes[index].name.as_str())
            .unwrap_or("")
    };
    let node = |index: usize| index.checked_sub(1).map(|index| &chart.nodes[index]);
    let vars = config
        .raw
        .as_ref()
        .and_then(|raw| raw.get("themeVariables"));
    let color = |key: &str| {
        vars.and_then(|vars| vars.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
    };
    let [fills, strokes, labels] = palette(config.theme.as_deref().unwrap_or("default"));
    let mut section_colors = BTreeMap::new();
    let mut label_colors = BTreeMap::new();
    for &id in &sections {
        let count = section_colors.len();
        section_colors.entry(name(id)).or_insert(count);
        if id != 0 {
            let count = label_colors.len();
            label_colors.entry(name(id)).or_insert(count);
        }
    }
    for &id in &leaves {
        let count = label_colors.len();
        label_colors.entry(name(id)).or_insert(count);
    }
    let section_color = |id, is_stroke| {
        let count = section_colors.get(name(id)).copied().unwrap_or(0) % 13;
        if count == 0 {
            return "transparent";
        }
        let key = if is_stroke { "cScalePeer" } else { "cScale" };
        let default = if is_stroke {
            strokes[count - 1]
        } else {
            fills[count - 1]
        };
        color(&format!("{key}{}", count - 1)).unwrap_or(default)
    };
    let label_color = |id| {
        let count = label_colors.get(name(id)).copied().unwrap_or(0) % 12;
        color(&format!("cScaleLabel{count}")).unwrap_or(labels[count])
    };
    let theme_style = vars.and_then(|vars| vars.get("treemap"));
    let title_color = theme_style
        .and_then(|v| v.get("titleColor"))
        .and_then(Value::as_str)
        .and_then(safe_css_value)
        .or_else(|| color("titleColor"))
        .unwrap_or("#333");
    let title_size = theme_style
        .and_then(|v| v.get("titleFontSize"))
        .and_then(Value::as_f64)
        .filter(|v| (1.0..=300.0).contains(v))
        .unwrap_or(14.0);
    let font = vars
        .and_then(|v| v.get("fontFamily"))
        .and_then(Value::as_str)
        .unwrap_or("\"trebuchet ms\",verdana,arial,sans-serif");
    let style = |node: Option<&Node>| {
        node.and_then(|n| n.class.as_deref())
            .and_then(|name| chart.classes.get(name))
    };
    let id_prefix: String = options
        .id_prefix
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let mut content = String::new();
    let mut bounds = None::<Rect>;
    if let Some(title) = title {
        let span = trebuchet_width(title, title_size);
        let _ = write!(
            content,
            r#"<text class="treemapTitle" x="{}" y="15" text-anchor="middle" dominant-baseline="middle" font-size="{}" fill="{}">{}</text>"#,
            num(width / 2.0),
            num(title_size),
            esc(title_color),
            esc(title)
        );
        include(
            &mut bounds,
            Rect {
                x0: (width - span) / 2.0,
                y0: 15.0 - title_size / 2.0,
                x1: (width + span) / 2.0,
                y1: 15.0 + title_size / 2.0,
            },
        );
    }
    let _ = write!(
        content,
        r#"<g class="treemapContainer" transform="translate(0, {})">"#,
        num(title_height)
    );
    for (position, &id) in sections.iter().enumerate() {
        if id == 0 {
            continue;
        }
        let tile = &tiles[id];
        let rect = tile.rect;
        let width = rect.width();
        let height = rect.height();
        let style = style(node(id));
        let fill = ink(style, "fill").unwrap_or_else(|| section_color(id, false));
        let stroke = ink(style, "stroke").unwrap_or_else(|| section_color(id, true));
        let border = ink(style, "stroke-width").unwrap_or("2");
        let label = ink(style, "color").unwrap_or_else(|| label_color(id));
        let clip = format!("clip-section-{id_prefix}-{position}");
        let _ = write!(
            content,
            r#"<g class="treemapSection" transform="translate({},{})"><rect class="treemapSectionHeader" width="{}" height="25" fill="none"/><rect class="treemapSection section{position}" width="{}" height="{}" fill="{}" fill-opacity="0.6" stroke="{}" stroke-width="{}" stroke-opacity="0.4"/><clipPath id="{clip}"><rect width="{}" height="25"/></clipPath>"#,
            num(rect.x0),
            num(rect.y0),
            num(width),
            num(width),
            num(height),
            esc(fill),
            esc(stroke),
            esc(border),
            num((width - 12.0).max(0.0))
        );
        let label_width = (width
            - if show_values && tile.total > 0.0 {
                56.0
            } else {
                12.0
            })
        .max(15.0);
        let label_text = truncate(name(id), label_width);
        let _ = write!(
            content,
            r#"<text class="treemapSectionLabel" x="6" y="12.5" dominant-baseline="middle" font-weight="bold" font-size="12" clip-path="url(#{clip})" fill="{}">{}</text>"#,
            esc(label),
            esc(&label_text)
        );
        if show_values && tile.total > 0.0 {
            let _ = write!(
                content,
                r#"<text class="treemapSectionValue" x="{}" y="12.5" text-anchor="end" dominant-baseline="middle" font-size="10" font-style="italic" fill="{}">{}</text>"#,
                num(width - 10.0),
                esc(label),
                esc(&format_value(tile.total, value_format))
            );
        }
        content.push_str("</g>");
        include(
            &mut bounds,
            shift_rect(
                Rect {
                    y1: rect.y1.max(rect.y0 + HEADER_HEIGHT),
                    ..rect
                },
                title_height,
            ),
        );
    }
    let complex = leaves.len() > 20;
    let (base_label, min_label, base_value, min_value, gap, margin, threshold) = if complex {
        (16.0, 4.0, 14.0, 4.0, 1.0, 2.0, 8.0)
    } else {
        (38.0, 8.0, 28.0, 6.0, 2.0, 4.0, 10.0)
    };
    for (position, &id) in leaves.iter().enumerate() {
        if id == 0 {
            continue;
        }
        let tile = &tiles[id];
        let rect = tile.rect;
        let style = style(node(id));
        let fill = ink(style, "fill").unwrap_or_else(|| section_color(tile.parent, false));
        let stroke = ink(style, "stroke").unwrap_or_else(|| section_color(tile.parent, false));
        let border = ink(style, "stroke-width").unwrap_or("3");
        let label = ink(style, "color").unwrap_or_else(|| label_color(id));
        let class = node(id)
            .and_then(|node| node.class.as_deref())
            .unwrap_or("");
        let width = rect.width();
        let height = rect.height();
        let clip = format!("clip-{id_prefix}-{position}");
        let _ = write!(
            content,
            r#"<g class="treemapNode treemapLeafGroup leaf{position} {}" transform="translate({},{})"><rect class="treemapLeaf" width="{}" height="{}" fill="{}" fill-opacity="0.3" stroke="{}" stroke-width="{}"/><clipPath id="{clip}"><rect width="{}" height="{}"/></clipPath>"#,
            esc(class),
            num(rect.x0),
            num(rect.y0),
            num(width),
            num(height),
            esc(fill),
            esc(stroke),
            esc(border),
            num((width - 4.0).max(0.0)),
            num((height - 4.0).max(0.0))
        );
        let available_width = width - 2.0 * margin;
        let available_height = height - 2.0 * margin;
        let value_size = |label: f64| (label * 0.6).round().clamp(min_value, base_value);
        let mut size = ink(style, "font-size")
            .and_then(|s| s.trim_end_matches("px").parse::<f64>().ok())
            .filter(|s| (1.0..=300.0).contains(s))
            .unwrap_or(base_label);
        while size > min_label
            && (trebuchet_width(name(id), size) > available_width
                || size + gap + value_size(size) > available_height)
        {
            size -= 1.0;
        }
        let visible = available_width >= threshold
            && available_height >= threshold
            && size >= min_label
            && (complex || trebuchet_width(name(id), size) <= available_width);
        let hidden = if !visible { r#" display="none""# } else { "" };
        let _ = write!(
            content,
            r#"<text class="treemapLabel" x="{}" y="{}" text-anchor="middle" dominant-baseline="middle" font-size="{}" clip-path="url(#{clip})" fill="{}"{hidden}>{}</text>"#,
            num(width / 2.0),
            num(height / 2.0),
            num(size),
            esc(label),
            esc(name(id))
        );
        if show_values {
            let text = if tile.total > 0.0 {
                format_value(tile.total, value_format)
            } else {
                String::new()
            };
            let value_size = value_size(size);
            let y = height / 2.0 + size / 2.0 + gap;
            let hidden = if !visible
                || y + value_size > height - 4.0
                || trebuchet_width(&text, value_size) > available_width
            {
                r#" display="none""#
            } else {
                ""
            };
            let _ = write!(
                content,
                r#"<text class="treemapValue" x="{}" y="{}" text-anchor="middle" dominant-baseline="hanging" font-size="{}" clip-path="url(#{clip})" fill="{}"{hidden}>{}</text>"#,
                num(width / 2.0),
                num(y),
                num(value_size),
                esc(label),
                esc(&text)
            );
        }
        content.push_str("</g>");
        include(&mut bounds, shift_rect(rect, title_height));
    }
    content.push_str("</g>");
    let bounds = bounds.unwrap_or_default();
    let svg_width = (bounds.width() + padding * 2.0).max(1.0);
    let svg_height = (bounds.height() + padding * 2.0).max(1.0);
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" id="{}" class="flowchart" role="graphics-document document" aria-roledescription="treemap" viewBox="{} {} {} {}" font-family="{}""#,
        esc(&options.id_prefix),
        num(bounds.x0 - padding),
        num(bounds.y0 - padding),
        num(svg_width),
        num(svg_height),
        esc(font)
    );
    if flag("useMaxWidth") {
        let _ = write!(
            svg,
            r#" width="100%" style="max-width: {}px;""#,
            num(svg_width)
        );
    } else {
        let _ = write!(
            svg,
            r#" width="{}" height="{}""#,
            num(svg_width),
            num(svg_height)
        );
    }
    svg.push('>');
    if let Some(title) = &chart.acc_title {
        let _ = write!(svg, "<title>{}</title>", esc(title));
    }
    if let Some(desc) = &chart.acc_description {
        let _ = write!(svg, "<desc>{}</desc>", esc(desc));
    }
    svg.push_str(&content);
    svg.push_str("</svg>");
    svg
}

fn ink<'a>(style: Option<&'a BTreeMap<String, String>>, property: &str) -> Option<&'a str> {
    style
        .and_then(|values| values.get(property))
        .and_then(|value| safe_css_value(value))
}

fn include(bounds: &mut Option<Rect>, value: Rect) {
    *bounds = Some(match *bounds {
        Some(existing) => Rect {
            x0: existing.x0.min(value.x0),
            y0: existing.y0.min(value.y0),
            x1: existing.x1.max(value.x1),
            y1: existing.y1.max(value.y1),
        },
        None => value,
    });
}

fn shift_rect(rect: Rect, dy: f64) -> Rect {
    Rect {
        y0: rect.y0 + dy,
        y1: rect.y1 + dy,
        ..rect
    }
}

fn truncate(text: &str, space: f64) -> String {
    let measure = |text: &str| arial_width(text, 12.0, FontStyle::Bold);
    if measure(text) <= space {
        return text.to_owned();
    }
    if measure("...") > space {
        return String::new();
    }
    let mut result = text.to_owned();
    while !result.is_empty() && measure(&result) + measure("...") > space {
        result.pop();
    }
    result.push_str("...");
    result
}

fn format_value(value: f64, format: &str) -> String {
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
