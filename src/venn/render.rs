use super::geometry::{boundary, fit, label_center, layout, Boundary, Point};
use super::theme::palette;
use super::{TextNode, Venn};
use crate::config::Value;
use crate::svg::{esc, num, safe_css_value};
use crate::text::{arial_width, FontStyle};
use crate::RenderOptions;
use std::collections::BTreeMap;
use std::fmt::Write;

/// Renders the regions as a set of scaled intersecting circles.
pub fn render(diagram: &Venn, options: &RenderOptions) -> String {
    let cfg = &diagram.config;
    let number = |field, default| {
        cfg.lookup("venn", field)
            .and_then(Value::as_f64)
            .filter(|value| (0.0..=100_000.0).contains(value))
            .unwrap_or(default)
    };
    let flag = |field, default| {
        cfg.lookup("venn", field)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    };
    let vars = cfg.raw.as_ref().and_then(|raw| raw.get("themeVariables"));
    let theme_color = |field: &str| {
        vars.and_then(|vars| vars.get(field))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
    };
    let theme = cfg.theme.as_deref().unwrap_or("redux-color");
    let palette = palette(theme);
    let dark = matches!(
        theme,
        "dark" | "neo-dark" | "redux-dark" | "redux-dark-color"
    );
    let config_palette: Vec<_> = (1..=8)
        .filter_map(|i| {
            theme_color(&format!("venn{i}")).or_else(|| palette.circles.get(i - 1).copied())
        })
        .collect();
    let primary = theme_color("primaryColor").unwrap_or(palette.primary);
    let text_color = theme_color("vennSetTextColor").unwrap_or(palette.text);
    let font = vars
        .and_then(|v| v.get("fontFamily"))
        .and_then(Value::as_str)
        .unwrap_or(palette.font);
    let width = number("width", 800.0).max(1.0);
    let height = number("height", 450.0).max(1.0);
    let scale = width / 1600.0;
    let title = diagram.title.as_deref().filter(|title| !title.is_empty());
    let title_height = if title.is_some() { 48.0 * scale } else { 0.0 };
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" id="{}" viewBox="0 0 {} {}" aria-roledescription="venn" role="graphics-document document" font-family="{}""#,
        esc(&options.id_prefix),
        num(width),
        num(height),
        esc(font)
    );
    if flag("useMaxWidth", true) {
        let _ = write!(svg, r#" width="100%" style="max-width: {}px;""#, num(width));
    } else {
        let _ = write!(svg, r#" width="{}" height="{}""#, num(width), num(height));
    }
    svg.push('>');
    if let Some(title) = title {
        let title_color = theme_color("vennTitleTextColor").unwrap_or(palette.title);
        draw_text(
            &mut svg,
            "venn-title",
            title,
            Point {
                x: width / 2.0,
                y: 32.0 * scale,
            },
            32.0 * scale,
            title_color,
            width,
        );
    }
    let _ = write!(
        svg,
        r#"<g transform="translate(0, {})">"#,
        num(title_height)
    );
    let (indices, mut circles, implicit) = layout(&diagram.regions);
    fit(&mut circles, width, (height - title_height).max(1.0), 15.0);
    let is_hand_drawn = cfg.look.as_deref() == Some("handDrawn");
    let id: String = options
        .id_prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut centers = BTreeMap::new();
    let mut regions: Vec<_> = diagram.regions.iter().chain(&implicit).collect();
    regions.sort_by_key(|region| region.sets.len());
    for region in regions {
        let member_indices: Vec<_> = region
            .sets
            .iter()
            .filter_map(|set| indices.get(set.as_str()).copied())
            .collect();
        if member_indices.len() != region.sets.len() || member_indices.is_empty() {
            continue;
        }
        let interior: Vec<_> = member_indices.iter().map(|index| circles[*index]).collect();
        let exterior: Vec<_> = circles
            .iter()
            .enumerate()
            .filter_map(|(index, circle)| (!member_indices.contains(&index)).then_some(*circle))
            .collect();
        let style = diagram.styles.get(&region.sets);
        let style_color = |name: &str| {
            style
                .and_then(|values| values.get(name))
                .and_then(|v| safe_css_value(v))
        };
        let label = region.label.as_deref().unwrap_or_else(|| {
            if region.sets.len() == 1 {
                region.sets[0].as_str()
            } else {
                ""
            }
        });
        let center = label_center(&interior, &exterior).or_else(|| label_center(&interior, &[]));
        let key = region.sets.join("_");
        if region.sets.len() == 1 {
            let index = member_indices[0];
            let default = config_palette
                .get(index % config_palette.len().max(1))
                .copied()
                .unwrap_or(primary);
            let fill = style_color("fill").unwrap_or(default);
            let stroke = style_color("stroke").unwrap_or(fill);
            let opacity = style_color("fill-opacity").unwrap_or("0.1");
            let stroke_width = style_color("stroke-width")
                .map(str::to_owned)
                .unwrap_or_else(|| num(5.0 * scale).to_string());
            let circle = interior[0];
            let _ = write!(
                svg,
                r#"<g class="venn-area venn-circle venn-set-{}" data-venn-sets="{}">"#,
                index % 8,
                esc(&key)
            );
            let pattern = format!("venn-{id}-set-{index}");
            if is_hand_drawn {
                hatch(&mut svg, &pattern, fill, -41.0 + 60.0 * index as f64);
            }
            let fill = if is_hand_drawn {
                format!("url(#{pattern})")
            } else {
                fill.to_owned()
            };
            let _ = write!(
                svg,
                r#"<circle cx="{}" cy="{}" r="{}" fill="{}" fill-opacity="{}" stroke="{}" stroke-width="{}" stroke-opacity="0.95"/>"#,
                num(circle.center.x),
                num(circle.center.y),
                num(circle.radius),
                esc(&fill),
                esc(opacity),
                esc(stroke),
                esc(&stroke_width)
            );
        } else {
            let _ = write!(
                svg,
                r#"<g class="venn-area venn-intersection" data-venn-sets="{}">"#,
                esc(&key)
            );
            let shape = path(boundary(&interior));
            if let Some((d, fill)) = shape.as_deref().zip(style_color("fill")) {
                let _ = write!(svg, r#"<path d="{}" fill="{}"/>"#, d, esc(fill));
            } else if let Some(d) = shape {
                let _ = write!(svg, r#"<path d="{}" fill="transparent"/>"#, d);
            }
        }
        if let Some((anchor, radius)) = center {
            centers.insert(region.sets.clone(), (anchor, radius, !label.is_empty()));
            let ink = style_color("color").unwrap_or({
                if region.sets.len() == 1 && dark {
                    "#f2f2f2"
                } else {
                    text_color
                }
            });
            draw_text(
                &mut svg,
                "label",
                label,
                anchor,
                48.0 * scale,
                ink,
                (radius * 2.0).max(70.0 * scale),
            );
        }
        svg.push_str("</g>");
    }
    let mut groups: BTreeMap<_, Vec<&TextNode>> = BTreeMap::new();
    for text in &diagram.text_nodes {
        groups.entry(&text.sets).or_default().push(text);
    }
    svg.push_str(r#"<g class="venn-text-nodes">"#);
    for (key, nodes) in groups {
        let Some(&(center, radius, has_label)) = centers.get(key) else {
            continue;
        };
        let debug = flag("useDebugLayout", false);
        let area_width = (80.0 * scale).max(radius * 1.9);
        let area_height = (60.0 * scale).max(radius * 1.9);
        let columns = (nodes.len() as f64).sqrt().ceil() as usize;
        let rows = (nodes.len() + columns - 1) / columns;
        let cell_width = area_width / columns as f64;
        let cell_height = area_height / rows as f64;
        let label_margin = if has_label {
            (32.0 * scale).min(radius * 0.25)
        } else {
            0.0
        };
        let shift = if nodes.len() <= 2 { 30.0 * scale } else { 0.0 };
        let left = center.x - area_width / 2.0;
        let top = center.y - area_height / 2.0 + label_margin + shift;
        svg.push_str(r#"<g class="venn-text-area">"#);
        if debug {
            let _ = write!(
                svg,
                r#"<circle class="venn-text-debug-circle" cx="{}" cy="{}" r="{}" fill="none" stroke="purple" stroke-dasharray="3 2"/>"#,
                num(center.x),
                num(center.y),
                num(radius)
            );
        }
        for (i, node) in nodes.iter().enumerate() {
            let x = left + cell_width * (i % columns) as f64;
            let y = top + cell_height * (i / columns) as f64;
            if debug {
                let _ = write!(
                    svg,
                    r#"<rect class="venn-text-debug-cell" x="{}" y="{}" width="{}" height="{}" fill="none" stroke="teal" stroke-dasharray="2 1.5"/>"#,
                    num(x),
                    num(y),
                    num(cell_width),
                    num(cell_height)
                );
            }
            let position = Point {
                x: x + cell_width / 2.0,
                y: y + cell_height / 2.0,
            };
            let color = diagram
                .styles
                .get(std::slice::from_ref(&node.id))
                .and_then(|v| v.get("color"))
                .and_then(|v| safe_css_value(v))
                .unwrap_or(text_color);
            draw_text(
                &mut svg,
                "venn-text-node",
                node.label.as_deref().unwrap_or(&node.id),
                position,
                40.0 * scale,
                color,
                cell_width * 0.9,
            );
        }
        svg.push_str("</g>");
    }
    svg.push_str("</g></g></svg>");
    svg
}

fn draw_text(
    out: &mut String,
    class: &str,
    label: &str,
    center: Point,
    size: f64,
    color: &str,
    max_width: f64,
) {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in label.split_whitespace() {
        if line.is_empty() {
            line.push_str(word);
            continue;
        }
        let candidate = format!("{line} {word}");
        if arial_width(&candidate, size, FontStyle::Regular) > max_width {
            lines.push(std::mem::take(&mut line));
            line.push_str(word);
        } else {
            line = candidate;
        }
    }
    lines.push(line);
    let start = center.y - ((lines.len() - 1) as f64) * size * 0.55;
    let _ = write!(
        out,
        r#"<text class="{class}" x="{}" y="{}" text-anchor="middle" dominant-baseline="middle" font-size="{}" fill="{}">"#,
        num(center.x),
        num(center.y),
        num(size),
        esc(color)
    );
    for (i, line) in lines.iter().enumerate() {
        let _ = write!(
            out,
            r#"<tspan x="{}" y="{}">{}</tspan>"#,
            num(center.x),
            num(start + i as f64 * size * 1.1),
            esc(line)
        );
    }
    out.push_str("</text>");
}

fn hatch(out: &mut String, id: &str, color: &str, angle: f64) {
    let _ = write!(
        out,
        r#"<defs><pattern id="{id}" width="8" height="8" patternUnits="userSpaceOnUse" patternTransform="rotate({})"><path d="M0 0H8" stroke="{}" stroke-width="2"/></pattern></defs>"#,
        num(angle),
        esc(color)
    );
}

fn path(boundary: Boundary) -> Option<String> {
    match boundary {
        Boundary::Empty => None,
        Boundary::Circle(c) => Some(format!(
            "M {} {} a {} {} 0 1 1 {} 0 a {} {} 0 1 1 {} 0 Z",
            num(c.center.x - c.radius),
            num(c.center.y),
            num(c.radius),
            num(c.radius),
            num(c.radius * 2.0),
            num(c.radius),
            num(c.radius),
            num(-c.radius * 2.0)
        )),
        Boundary::Arcs(arcs) => {
            let first = arcs.first()?;
            let mut path = format!("M {} {}", num(first.from.x), num(first.from.y));
            for arc in arcs {
                let _ = write!(
                    path,
                    " A {} {} 0 {} 1 {} {}",
                    num(arc.radius),
                    num(arc.radius),
                    u8::from(arc.sweep > std::f64::consts::PI),
                    num(arc.to.x),
                    num(arc.to.y)
                );
            }
            path.push_str(" Z");
            Some(path)
        }
    }
}
