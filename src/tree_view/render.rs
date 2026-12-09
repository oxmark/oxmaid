//! TreeView rendering, after Mermaid 12.3's treeView `renderer.ts`,
//! `styles.ts` and `icons.ts`.

use super::{metrics, TreeView};
use crate::config::{DiagramConfig, Value};
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::styles::{fill_with, stylesheet, user_styles, StyleOptions};
use crate::theme::{Theme, V};
use crate::RenderOptions;

const STYLES: &str = r#"
    .treeView-node-label {
        font-size: ${labelFontSize};
        fill: ${labelColor};
        white-space: pre;
    }
    .treeView-node-dir {
        font-weight: bold;
    }
    .treeView-node-line {
        stroke: ${lineColor};
    }
    .treeView-node-icon {
        color: ${iconColor};
    }
    .treeView-node-description {
        font-size: ${labelFontSize};
        fill: ${descriptionColor};
        font-style: italic;
        white-space: pre;
    }
    .treeView-highlight-bg {
        fill: ${highlightBg};
        stroke: ${highlightStroke};
        stroke-width: 1;
    }
    "#;

/// `defaultTreeViewDiagramStyles`.
const STYLE_DEFAULTS: [(&str, &str); 7] = [
    ("labelFontSize", "16px"),
    ("labelColor", "black"),
    ("lineColor", "black"),
    ("iconColor", "#546e7a"),
    ("descriptionColor", "#6a9955"),
    ("highlightBg", "rgba(255, 193, 7, 0.15)"),
    ("highlightStroke", "#ffc107"),
];

const ICON_SIZE: f64 = 14.0;
const ICON_GAP: f64 = 4.0;
const DESC_GAP: f64 = 16.0;

/// The built-in `mermaid-treeview` icons and Mermaid's `unknownIcon`, as
/// `getIconSVG(icon, { width: 14, height: 14 })` returns them once the
/// browser has parsed them.
const FOLDER_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24"><path fill="currentColor" d="M10.59 4.59A2 2 0 0 0 9.17 4H4a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.17z"></path></svg>"#;
const FILE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24"><path fill="currentColor" fill-rule="evenodd" d="M6 2a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8.83a2 2 0 0 0-.59-1.42l-4.82-4.82A2 2 0 0 0 13.17 2H6Zm7.5 1.9l4.6 4.6h-3.6a1 1 0 0 1-1-1V3.9Z" clip-rule="evenodd"></path></svg>"#;
const UNKNOWN_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 80 80"><g><rect width="80" height="80" style="fill: #087ebf; stroke-width: 0px;"></rect><text transform="translate(21.16 64.67)" style="fill: #fff; font-family: ArialMT, Arial; font-size: 67.75px;"><tspan x="0" y="0">?</tspan></text></g></svg>"##;

const ICON_PREFIX: &str = "mermaid-treeview";

/// The resolved `treeView` configuration (`cleanAndMerge` over the defaults).
struct Config<'a> {
    row_indent: f64,
    padding_x: f64,
    padding_y: f64,
    line_thickness: f64,
    show_icons: bool,
    use_max_width: bool,
    default_icon_pack: String,
    raw: Option<&'a Value>,
}

impl<'a> Config<'a> {
    fn new(config: &'a DiagramConfig) -> Self {
        let raw = config.raw.as_ref().and_then(|r| r.get("treeView"));
        let number = |key: &str, default: f64| {
            raw.and_then(|r| r.get(key))
                .and_then(Value::as_f64)
                .unwrap_or(default)
        };
        let flag = |key: &str, default: bool| {
            raw.and_then(|r| r.get(key))
                .and_then(Value::as_bool)
                .unwrap_or(default)
        };
        Config {
            row_indent: number("rowIndent", 10.0),
            padding_x: number("paddingX", 5.0),
            padding_y: number("paddingY", 5.0),
            line_thickness: number("lineThickness", 1.0),
            show_icons: flag("showIcons", false),
            use_max_width: flag("useMaxWidth", true),
            default_icon_pack: raw
                .and_then(|r| r.get("defaultIconPack"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            raw,
        }
    }

    fn map_entry(&self, map: &str, key: &str) -> Option<&'a str> {
        self.raw
            .and_then(|r| r.get(map))
            .and_then(|m| m.get(key))
            .and_then(Value::as_str)
    }
}

/// A node of the tree as Mermaid's db holds it: the synthetic `/` root
/// first, then the parsed nodes.
struct Item<'a> {
    name: &'a str,
    directory: bool,
    icon: Option<&'a str>,
    class: Option<&'a str>,
    description: Option<&'a str>,
    children: Vec<usize>,
    bbox: (f64, f64, f64, f64),
}

struct RenderInfo {
    item: usize,
    group: NodeId,
    label_right: f64,
    center_y: f64,
    rect: Option<NodeId>,
}

/// Renders a TreeView diagram to SVG, as Mermaid 12.3's treeView renderer.
pub fn render(tree: &TreeView, options: &RenderOptions) -> String {
    let cfg = Config::new(&tree.config);
    let theme = Theme::resolve(&tree.config, "treeView");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: tree.config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    let overrides = theme.get("treeView");
    let style = |name: &str| -> String {
        match overrides.get(name) {
            v if v.is_nullish() => STYLE_DEFAULTS
                .iter()
                .find(|(k, _)| *k == name)
                .map_or_else(String::new, |(_, v)| (*v).to_string()),
            v => v.to_js_string(),
        }
    };
    let diagram_css = fill_with(STYLES, &mut |e| style(e));
    let css = stylesheet(&style_options, &diagram_css, &user_styles(&tree.config));
    let font_size = label_font_size(&overrides.get("labelFontSize")).unwrap_or(16.0);

    let mut items = vec![Item {
        name: "/",
        directory: true,
        icon: None,
        class: None,
        description: None,
        children: Vec::new(),
        bbox: (0.0, 0.0, 0.0, 0.0),
    }];
    for node in &tree.nodes {
        let parent = node.parent.map_or(0, |p| p + 1);
        let index = items.len();
        items.push(Item {
            name: &node.name,
            directory: node.directory,
            icon: node.icon.as_deref(),
            class: node.class.as_deref(),
            description: node.description.as_deref(),
            children: Vec::new(),
            bbox: (0.0, 0.0, 0.0, 0.0),
        });
        if parent < index {
            items[parent].children.push(index);
        }
    }

    let mut dom = doc::root(id);
    let tree_elem = dom.append(Dom::ROOT, "g");
    dom.attr(tree_elem, "class", "tree-view");

    let mut state = Draw {
        dom: &mut dom,
        elem: tree_elem,
        cfg: &cfg,
        font_size,
        total_height: 0.0,
        total_width: 0.0,
        infos: Vec::new(),
    };
    state.process(&mut items, 0, 0);

    // Phase 2: descriptions, aligned to a common column.
    if state
        .infos
        .iter()
        .any(|ri| items[ri.item].description.is_some())
    {
        let max_right = state
            .infos
            .iter()
            .map(|ri| ri.label_right)
            .fold(f64::NEG_INFINITY, f64::max);
        let desc_x = max_right + DESC_GAP;
        for ri in &state.infos {
            let Some(description) = items[ri.item].description else {
                continue;
            };
            let text = state.dom.append(ri.group, "text");
            state.dom.text(text, description);
            state
                .dom
                .attr(text, "dominant-baseline", "middle")
                .attr(text, "class", "treeView-node-description")
                .num(text, "x", desc_x)
                .num(text, "y", ri.center_y);
            let (width, _) = bbox(description, font_size, Style::Italic);
            state.total_width = state.total_width.max(desc_x + width + cfg.padding_x);
        }
    }

    // Phase 3: highlight rects span the whole tree.
    for ri in &state.infos {
        if let Some(rect) = ri.rect {
            let x = items[ri.item].bbox.0;
            let width = state.total_width - x + 8.0;
            state.dom.num(rect, "width", width);
            state.total_width = state.total_width.max(x + width + 2.0);
        }
    }
    let (total_width, total_height) = (state.total_width, state.total_height);

    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "-{} 0 {} {}",
            js_num(cfg.line_thickness / 2.0),
            js_num(total_width),
            js_num(total_height)
        ),
    );
    doc::configure_size(
        &mut dom,
        js_num(total_height),
        js_num(total_width),
        cfg.use_max_width,
    );
    doc::finish(
        dom,
        id,
        "treeView",
        tree.acc_title.as_deref(),
        tree.acc_description.as_deref(),
        css,
    )
}

/// The pixel size Chromium measures labels with: `labelFontSize` when it is
/// a valid CSS length in pixels, else the inherited 16px.
fn label_font_size(v: &V) -> Option<f64> {
    let s = match v {
        V::Undef | V::Null => return Some(16.0),
        v => v.to_js_string(),
    };
    s.trim()
        .strip_suffix("px")
        .and_then(|n| n.trim_end().parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n >= 0.0)
}

struct Draw<'d, 'c> {
    dom: &'d mut Dom,
    elem: NodeId,
    cfg: &'c Config<'c>,
    font_size: f64,
    total_height: f64,
    total_width: f64,
    infos: Vec<RenderInfo>,
}

impl Draw<'_, '_> {
    fn process(&mut self, items: &mut [Item<'_>], index: usize, depth: usize) {
        self.draw_node(items, index, depth);
        let children = items[index].children.clone();
        for &child in &children {
            self.process(items, child, depth + 1);
        }
        let (x, y, _, height) = items[index].bbox;
        if let Some(&last) = children.last() {
            let (_, end_y, _, end_height) = items[last].bbox;
            let t = self.cfg.line_thickness;
            self.line(
                x + self.cfg.padding_x,
                y + height,
                x + self.cfg.padding_x,
                end_y + end_height / 2.0 + t / 2.0,
            );
        }
    }

    fn draw_node(&mut self, items: &mut [Item<'_>], index: usize, depth: usize) {
        let cfg = self.cfg;
        let indent = depth as f64 * (cfg.row_indent + cfg.padding_x);
        let y = self.total_height;
        let info = self.position_label(items, index, indent, y);
        self.infos.push(info);
        let (_, _, width, height) = items[index].bbox;
        self.line(
            indent - cfg.row_indent,
            y + height / 2.0,
            indent,
            y + height / 2.0,
        );
        self.total_width = self.total_width.max(indent + width);
        self.total_height += height;
    }

    fn position_label(
        &mut self,
        items: &mut [Item<'_>],
        index: usize,
        x: f64,
        y: f64,
    ) -> RenderInfo {
        let cfg = self.cfg;
        let item = &items[index];
        let group = self.dom.append(self.elem, "g");
        let mut classes = String::from("treeView-node-label");
        if item.directory {
            classes.push_str(" treeView-node-dir");
        }
        if let Some(class) = item.class.filter(|c| !c.is_empty()) {
            classes.push(' ');
            classes.push_str(class);
        }
        let icon = node_icon(item, cfg);
        if let Some(icon) = &icon {
            let g = self.dom.append(group, "g");
            self.dom.attr(g, "class", "treeView-node-icon").attr(
                g,
                "transform",
                format!(
                    "translate({}, {})",
                    js_num(x + cfg.padding_x),
                    js_num(y + cfg.padding_y)
                ),
            );
            let svg = match icon.as_str() {
                "mermaid-treeview:folder" => FOLDER_SVG,
                "mermaid-treeview:file" => FILE_SVG,
                _ => UNKNOWN_SVG,
            };
            self.dom.append_raw(g, svg.to_string());
        }
        let label = self.dom.append(group, "text");
        self.dom.text(label, item.name);
        self.dom
            .attr(label, "dominant-baseline", "middle")
            .attr(label, "class", classes);
        let style = if item.directory {
            Style::Bold
        } else {
            Style::Regular
        };
        let (label_width, label_height) = bbox(item.name, self.font_size, style);
        let icon_offset = if icon.is_some() {
            ICON_SIZE + ICON_GAP
        } else {
            0.0
        };
        let height = label_height + cfg.padding_y * 2.0;
        let label_x = x + cfg.padding_x + icon_offset;
        self.dom.num(label, "x", label_x);
        self.dom.num(label, "y", y + height / 2.0);
        let width = label_width + cfg.padding_x * 2.0 + icon_offset;
        let highlight = item
            .class
            .is_some_and(|c| c.split_whitespace().any(|c| c == "highlight"));
        items[index].bbox = (x, y, width, height);
        let rect = highlight.then(|| {
            let rect = self.dom.prepend(group, "rect");
            self.dom
                .num(rect, "x", x)
                .num(rect, "y", y + 1.0)
                .attr(rect, "width", "0")
                .num(rect, "height", height - 2.0)
                .attr(rect, "rx", "3")
                .attr(rect, "class", "treeView-highlight-bg");
            rect
        });
        RenderInfo {
            item: index,
            group,
            label_right: label_x + label_width,
            center_y: y + height / 2.0,
            rect,
        }
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        let line = self.dom.append(self.elem, "line");
        self.dom
            .num(line, "x1", x1)
            .num(line, "y1", y1)
            .num(line, "x2", x2)
            .num(line, "y2", y2)
            .num(line, "stroke-width", self.cfg.line_thickness)
            .attr(line, "class", "treeView-node-line");
    }
}

/// `getNodeIcon`: the qualified icon reference to draw, if any.
fn node_icon(item: &Item<'_>, cfg: &Config<'_>) -> Option<String> {
    match item.icon {
        Some("none") => return None,
        Some(icon) if !icon.is_empty() => return Some(qualify_icon(icon, cfg)),
        _ => {}
    }
    if !cfg.show_icons {
        return None;
    }
    if !item.directory {
        match detect_icon(item.name, cfg) {
            Some("none") => return None,
            Some(icon) if !icon.is_empty() => return Some(qualify_icon(icon, cfg)),
            _ => {}
        }
    }
    Some(format!(
        "{ICON_PREFIX}:{}",
        if item.directory { "folder" } else { "file" }
    ))
}

/// `detectIcon`: the `filenameIcons` entry of the name, else the
/// `extensionIcons` entry of its extension (with or without the dot).
fn detect_icon<'a>(name: &str, cfg: &Config<'a>) -> Option<&'a str> {
    if let Some(icon) = cfg
        .map_entry("filenameIcons", name)
        .filter(|s| !s.is_empty())
    {
        return Some(icon);
    }
    let dot = name.rfind('.').filter(|&i| i > 0)?;
    let ext = name[dot..].to_lowercase();
    cfg.map_entry("extensionIcons", &ext)
        .or_else(|| cfg.map_entry("extensionIcons", &ext[1..]))
}

/// `qualifyIcon`: built-in names win, then the `defaultIconPack`.
fn qualify_icon(icon: &str, cfg: &Config<'_>) -> String {
    if icon.contains(':') {
        icon.to_string()
    } else if matches!(icon, "folder" | "file") || cfg.default_icon_pack.is_empty() {
        format!("{ICON_PREFIX}:{icon}")
    } else {
        format!("{}:{icon}", cfg.default_icon_pack)
    }
}

#[derive(Clone, Copy)]
enum Style {
    Regular,
    Bold,
    Italic,
}

/// Whether `c` is drawn from the color emoji font (Noto Color Emoji).
fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF)
}

/// `getBBox()` width and height of a `<text>` with `dominant-baseline:
/// middle` and `white-space: pre`, set in Arial (Liberation Sans), as
/// Chromium reports them (single-precision floats).
///
/// The width is the advances rounded up to layout units (1/64 px), widened
/// by each glyph's ink rounded out to whole pixels. The height is the font's
/// rounded ascent and descent, widened by glyph ink, placed around the
/// `middle` baseline shift (half the x-height) and snapped to layout units.
fn bbox(text: &str, size: f64, style: Style) -> (f64, f64) {
    use crate::font_metrics as m;
    if text.is_empty() {
        return (0.0, 0.0);
    }
    type Font = (
        &'static [u16],
        &'static [(u8, u8, i16)],
        &'static [(i16, i16, i16, i16)],
    );
    let (advances, kerning, ink): Font = match style {
        Style::Regular => (&m::REGULAR_ADVANCE, &m::REGULAR_KERN, &metrics::REGULAR),
        Style::Bold => (&m::BOLD_ADVANCE, &m::BOLD_KERN, &metrics::BOLD),
        Style::Italic => (&m::ITALIC_ADVANCE, &m::ITALIC_KERN, &metrics::ITALIC),
    };
    let px = size / 2048.0;
    let emoji_advance = 136.0 * size / 109.0;
    let (mut x, mut left, mut right) = (0.0_f64, 0.0_f64, 0.0_f64);
    let (mut ink_top, mut ink_bottom) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut prev: Option<char> = None;
    // `white-space: pre` keeps the spaces; SVG text draws line breaks as spaces.
    for c in text
        .chars()
        .map(|c| if matches!(c, '\n' | '\r') { ' ' } else { c })
    {
        let code = c as u32;
        if let Some(p) = prev {
            if let (Ok(a), Ok(b)) = (u8::try_from(p as u32), u8::try_from(code)) {
                if let Ok(i) = kerning.binary_search_by(|k| (k.0, k.1).cmp(&(a, b))) {
                    x += f64::from(kerning[i].2) * px;
                }
            }
        }
        let glyph = code
            .checked_sub(m::FIRST)
            .map(|i| i as usize)
            .filter(|&i| i < advances.len());
        if let Some(i) = glyph {
            let (x0, x1, y0, y1) = ink[i];
            if x0 != x1 {
                left = left.min(x + (f64::from(x0) * px).floor());
                right = right.max(x + (f64::from(x1) * px).ceil());
                ink_top = ink_top.max((f64::from(y1) * px).ceil());
                ink_bottom = ink_bottom.max((-f64::from(y0) * px).ceil());
            }
            x += f64::from(advances[i]) * px;
        } else if is_emoji(c) {
            right = right.max(x + emoji_advance.ceil());
            ink_top = ink_top.max((101.0 * size / 109.0).ceil());
            ink_bottom = ink_bottom.max((27.0 * size / 109.0).ceil());
            x += emoji_advance;
        } else if (0x200B..=0x200D).contains(&code)
            || (0xFE00..=0xFE0F).contains(&code)
            || code == 0xFEFF
        {
        } else if code >= 0x2E80 {
            x += size;
        } else {
            x += 1139.0 * px;
        }
        prev = Some(c);
    }
    let width = crate::text::layout_units(x).max(right) - left;

    // Vertical extents in layout units, around the `middle` baseline shift.
    // On a tie, every edge rounds down but the font box bottom, which rounds up.
    let shift = size * 1082.0 / 4096.0 * 64.0;
    let ascent = (1854.0 * px).round() * 64.0;
    let descent = (434.0 * px).round() * 64.0;
    let near = |v: f64, tie_up: bool| {
        if (v - v.floor() - 0.5).abs() < 1e-9 {
            if tie_up {
                v.ceil()
            } else {
                v.floor()
            }
        } else {
            v.round()
        }
    };
    let mut top = near(shift - ascent, false);
    let mut bottom = near(shift + descent, true);
    if ink_top > f64::NEG_INFINITY {
        top = top.min(near(shift - ink_top * 64.0, false));
        bottom = bottom.max(near(shift + ink_bottom * 64.0, false));
    }
    let height = (bottom - top) / 64.0;
    (f64::from(width as f32), f64::from(height as f32))
}
