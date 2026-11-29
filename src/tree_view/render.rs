use super::{Node, TreeView};
use crate::config::{DiagramConfig, Value};
use crate::svg::{esc, num, safe_css_value};
use crate::text::{arial_width, trebuchet_width, FontStyle};
use crate::RenderOptions;
use std::fmt::Write;

// Original built-in TreeView icons from Mermaid 12.3.0 (MIT).
const FOLDER: &str = "M10.59 4.59A2 2 0 0 0 9.17 4H4a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.17z";
const FILE: &str = "M6 2a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8.83a2 2 0 0 0-.59-1.42l-4.82-4.82A2 2 0 0 0 13.17 2H6Zm7.5 1.9l4.6 4.6h-3.6a1 1 0 0 1-1-1V3.9Z";

struct Row<'a> {
    node: &'a Node,
    depth: usize,
    x: f64,
    y: f64,
    height: f64,
    label_x: f64,
    icon: Option<Icon>,
    highlight: Option<f64>,
    last_child: Option<usize>,
}

#[derive(Clone, Copy)]
enum Icon {
    File,
    Folder,
    Unknown,
}

/// Draws file labels, aligned descriptions, and connectors in depth-first order.
pub fn render(tree: &TreeView, options: &RenderOptions) -> String {
    let cfg = &tree.config;
    let number = |key, default| {
        cfg.lookup("treeView", key)
            .and_then(Value::as_f64)
            .filter(|v| (0.0..=2_000.0).contains(v))
            .unwrap_or(default)
    };
    let flag = |key, default| {
        cfg.lookup("treeView", key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    };
    let theme = cfg.raw.as_ref().and_then(|raw| raw.get("themeVariables"));
    let style = theme.and_then(|theme| theme.get("treeView"));
    let color = |key, default| {
        style
            .and_then(|style| style.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(default)
    };
    let dark = matches!(
        cfg.theme.as_deref(),
        Some("dark" | "neo-dark" | "redux-dark" | "redux-dark-color")
    );
    let ink = color("labelColor", if dark { "#eee" } else { "black" });
    let line_ink = color("lineColor", ink);
    let icon_ink = color("iconColor", "#546e7a");
    let description_ink = color("descriptionColor", "#6a9955");
    let highlight_bg = color("highlightBg", "rgba(255, 193, 7, 0.15)");
    let highlight_stroke = color("highlightStroke", "#ffc107");
    let size = style
        .and_then(|v| v.get("labelFontSize"))
        .and_then(Value::as_f64)
        .filter(|v| (1.0..=400.0).contains(v))
        .unwrap_or(16.0);
    let font = theme
        .and_then(|theme| theme.get("fontFamily"))
        .and_then(Value::as_str)
        .unwrap_or("\"trebuchet ms\",verdana,arial,sans-serif");
    let use_trebuchet = font.to_ascii_lowercase().contains("trebuchet");
    let text_width = |text: &str, font_style| {
        if use_trebuchet {
            match (font_style, text) {
                (FontStyle::Bold, "/") => 6.25 * size / 16.0,
                (FontStyle::Bold, _) => {
                    trebuchet_width(text, size) + arial_width(text, size, FontStyle::Bold)
                        - arial_width(text, size, FontStyle::Regular)
                }
                _ => trebuchet_width(text, size),
            }
        } else {
            arial_width(text, size, font_style)
        }
    };
    let padding_x = number("paddingX", 5.0);
    let padding_y = number("paddingY", 5.0);
    let indent = number("rowIndent", 10.0);
    let stroke = number("lineThickness", 1.0);
    let row_height = (size * 1.171875).round() + 2.0 * padding_y;
    let root = Node {
        name: "/".into(),
        directory: true,
        parent: None,
        description: None,
        class: None,
        icon: None,
    };
    let mut rows = Vec::<Row<'_>>::with_capacity(tree.nodes.len() + 1);
    let mut label_end = 0.0_f64;
    let mut height = 0.0;
    for (index, node) in std::iter::once(&root).chain(&tree.nodes).enumerate() {
        let depth = if index == 0 {
            0
        } else {
            let parent = node
                .parent
                .filter(|&i| i < index - 1)
                .map_or(0, |index| index + 1);
            rows[parent].last_child = Some(index);
            rows[parent].depth + 1
        };
        let x = depth as f64 * (indent + padding_x);
        let icon = resolve_icon(node, cfg, flag("showIcons", false));
        let label_x = x + padding_x + if icon.is_some() { 18.0 } else { 0.0 };
        let emoji = node
            .name
            .chars()
            .filter(|&ch| matches!(ch, '\u{1f300}'..='\u{1faff}'))
            .count();
        let own_height = if emoji == 0 {
            row_height
        } else {
            (size * 1.375).round() + 2.0 * padding_y
        };
        let end = label_x
            + emoji as f64 * size / 4.0
            + text_width(
                &node.name,
                if node.directory {
                    FontStyle::Bold
                } else {
                    FontStyle::Regular
                },
            );
        label_end = label_end.max(end);
        rows.push(Row {
            node,
            depth,
            x,
            y: height,
            height: own_height,
            label_x,
            icon,
            highlight: None,
            last_child: None,
        });
        height += own_height;
    }
    let description_x = label_end + 16.0;
    let mut width = label_end + padding_x;
    for row in &rows {
        if let Some(description) = &row.node.description {
            width =
                width.max(description_x + text_width(description, FontStyle::Italic) + padding_x);
        }
    }
    for row in &mut rows {
        if row.node.class.as_deref() == Some("highlight") {
            row.highlight = Some(width - row.x + 8.0);
            width += 10.0;
        }
    }
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" id="{}" viewBox="{} 0 {} {}" role="graphics-document document" aria-roledescription="treeView" font-family="{}" xml:space="preserve""#,
        esc(&options.id_prefix),
        num(-stroke / 2.0),
        num(width.max(1.0)),
        num(height),
        esc(font)
    );
    if flag("useMaxWidth", true) {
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
    if tree.acc_title.is_some() {
        let _ = write!(
            svg,
            r#" aria-labelledby="chart-title-{}""#,
            esc(&options.id_prefix)
        );
    }
    if tree.acc_description.is_some() {
        let _ = write!(
            svg,
            r#" aria-describedby="chart-desc-{}""#,
            esc(&options.id_prefix)
        );
    }
    svg.push('>');
    if let Some(title) = &tree.acc_title {
        let _ = write!(
            svg,
            r#"<title id="chart-title-{}">{}</title>"#,
            esc(&options.id_prefix),
            esc(title)
        );
    }
    if let Some(desc) = &tree.acc_description {
        let _ = write!(
            svg,
            r#"<desc id="chart-desc-{}">{}</desc>"#,
            esc(&options.id_prefix),
            esc(desc)
        );
    }
    svg.push_str(r#"<g class="tree-view">"#);
    for row in &rows {
        let y = row.y;
        let center = y + row.height / 2.0;
        svg.push_str("<g>");
        if let Some(width) = row.highlight {
            let _ = write!(
                svg,
                r#"<rect class="treeView-highlight-bg" x="{}" y="{}" width="{}" height="{}" rx="3" fill="{}" stroke="{}"/>"#,
                num(row.x),
                num(y + 1.0),
                num(width),
                num((row.height - 2.0).max(0.0)),
                esc(highlight_bg),
                esc(highlight_stroke)
            );
        }
        if let Some(icon) = row.icon {
            draw_icon(&mut svg, icon, row.x + padding_x, y + padding_y, icon_ink);
        }
        let directory = if row.node.directory {
            " treeView-node-dir"
        } else {
            ""
        };
        let class = row.node.class.as_deref().unwrap_or_default();
        let font_weight = if row.node.directory { "bold" } else { "normal" };
        let _ = write!(
            svg,
            r#"<text class="treeView-node-label{directory} {}" x="{}" y="{}" dominant-baseline="middle" font-size="{}" font-weight="{font_weight}" fill="{}">{}</text>"#,
            esc(class),
            num(row.label_x),
            num(center),
            num(size),
            esc(ink),
            esc(&row.node.name)
        );
        if let Some(description) = &row.node.description {
            let _ = write!(
                svg,
                r#"<text class="treeView-node-description" x="{}" y="{}" dominant-baseline="middle" font-size="{}" font-style="italic" fill="{}">{}</text>"#,
                num(description_x),
                num(center),
                num(size),
                esc(description_ink),
                esc(description)
            );
        }
        svg.push_str("</g>");
        line(
            &mut svg,
            [row.x - indent, center, row.x, center],
            stroke,
            line_ink,
        );
    }
    for row in rows.iter().rev() {
        if let Some(last) = row.last_child {
            let x = row.x + padding_x;
            let start = row.y + row.height;
            let end = rows[last].y + rows[last].height / 2.0 + stroke / 2.0;
            line(&mut svg, [x, start, x, end], stroke, line_ink);
        }
    }
    svg.push_str("</g></svg>");
    svg
}

fn resolve_icon(node: &Node, config: &DiagramConfig, show: bool) -> Option<Icon> {
    let configured = config
        .lookup("treeView", "filenameIcons")
        .and_then(|map| map.get(&node.name))
        .and_then(Value::as_str)
        .or_else(|| {
            let (stem, suffix) = node.name.rsplit_once('.')?;
            if stem.is_empty() {
                return None;
            }
            let suffix = suffix.to_ascii_lowercase();
            let map = config.lookup("treeView", "extensionIcons")?;
            map.get(&format!(".{suffix}"))
                .or_else(|| map.get(&suffix))
                .and_then(Value::as_str)
        });
    let icon = node
        .icon
        .as_deref()
        .or_else(|| (show && !node.directory).then_some(configured).flatten());
    match icon {
        Some("none" | "") => None,
        Some("file" | "mermaid-treeview:file") => Some(Icon::File),
        Some("folder" | "mermaid-treeview:folder") => Some(Icon::Folder),
        Some(_) => Some(Icon::Unknown),
        None if show => Some(if node.directory {
            Icon::Folder
        } else {
            Icon::File
        }),
        None => None,
    }
}

fn draw_icon(svg: &mut String, icon: Icon, x: f64, y: f64, color: &str) {
    let _ = write!(
        svg,
        r#"<g class="treeView-node-icon" transform="translate({}, {})">"#,
        num(x),
        num(y)
    );
    match icon {
        Icon::Folder|Icon::File=>{
            let path=if matches!(icon,Icon::Folder){FOLDER}else{FILE};
            let _=write!(svg,r#"<svg width="14" height="14" viewBox="0 0 24 24"><path d="{path}" fill="{}" fill-rule="evenodd"/></svg>"#,esc(color));
        }
        Icon::Unknown=>svg.push_str(r##"<svg width="14" height="14" viewBox="0 0 80 80"><rect width="80" height="80" fill="#087ebf"/><text x="21.16" y="64.67" font-family="Arial" font-size="67.75" fill="#fff">?</text></svg>"##),
    }
    svg.push_str("</g>");
}

fn line(svg: &mut String, [x1, y1, x2, y2]: [f64; 4], width: f64, color: &str) {
    let _ = write!(
        svg,
        r#"<line class="treeView-node-line" x1="{}" y1="{}" x2="{}" y2="{}" stroke-width="{}" stroke="{}"/>"#,
        num(x1),
        num(y1),
        num(x2),
        num(y2),
        num(width),
        esc(color)
    );
}
