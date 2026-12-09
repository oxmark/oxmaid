//! Mermaid 12.3's C4 renderer (`c4Renderer.ts`, `svgDraw.ts`): elements are
//! drawn with the unified shapes (`c4ShapeAdapter.ts`) and laid out on the
//! legacy grid, boundaries and relationships are drawn as before.

use crate::browser_math::{BrowserMath, BrowserMath64};
use std::collections::BTreeMap;

use super::label::{c4_label, f32r, text_height, text_width, tspans, Label, Rect32};
use super::path_bounds::Path;
use super::{ElementKind, Kind, RelationshipKind, Shape, C4};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::theme::Theme;
use crate::RenderOptions;

const STYLES: &str = r#".person {
    stroke: ${options.personBorder};
    fill: ${options.personBkg};
  }
${elementFontStyles()}

  /* The element font colour is set inline per element (default white); the
     label text takes it via currentColor. */
  .c4-shape .label,
  .c4-shape .label text {
    color: inherit;
    fill: currentColor;
  }
  /* Structurizr typography: bold name, smaller stereotype/type and description lines. */
  .c4-shape .label .c4-name {
    font-weight: bold;
  }
  .c4-shape .label .c4-type {
    font-size: 0.75em;
  }
  .c4-shape .label .c4-descr {
    font-size: 0.82em;
  }
  .c4-shape .basic,
  .c4-shape rect,
  .c4-shape path,
  .c4-shape circle,
  .c4-shape ellipse,
  .c4-shape line {
    stroke-width: 2px;
  }
"#;

/// The C4 element types, internal and external, that carry per-type config.
const ELEMENT_TYPES: [&str; 20] = [
    "person",
    "external_person",
    "system",
    "external_system",
    "system_db",
    "external_system_db",
    "system_queue",
    "external_system_queue",
    "container",
    "external_container",
    "container_db",
    "external_container_db",
    "container_queue",
    "external_container_queue",
    "component",
    "external_component",
    "component_db",
    "external_component_db",
    "component_queue",
    "external_component_queue",
];

const DEFAULT_FONT: &str = "\"Open Sans\", sans-serif";

const ICONS: &str = concat!(
    r##"<defs><symbol id="ID-computer" width="24" height="24"><path transform="scale(.5)" d="M2 2v13h20v-13h-20zm18 11h-16v-9h16v9zm-10.228 6l.466-1h3.524l.467 1h-4.457zm14.228 3h-24l2-6h2.104l-1.33 4h18.45l-1.297-4h2.073l2 6zm-5-10h-14v-7h14v7z"></path></symbol></defs>"##,
    r##"<defs><symbol id="ID-database" fill-rule="evenodd" clip-rule="evenodd"><path transform="scale(.5)" d=""##,
    include_str!("database.txt"),
    r##""></path></symbol></defs>"##,
    r##"<defs><symbol id="ID-clock" width="24" height="24"><path transform="scale(.5)" d="M12 2c5.514 0 10 4.486 10 10s-4.486 10-10 10-10-4.486-10-10 4.486-10 10-10zm0-2c-6.627 0-12 5.373-12 12s5.373 12 12 12 12-5.373 12-12-5.373-12-12-12zm5.848 12.459c.202.038.202.333.001.372-1.907.361-6.045 1.111-6.547 1.111-.719 0-1.301-.582-1.301-1.301 0-.512.77-5.447 1.125-7.445.034-.192.312-.181.343.014l.985 6.238 5.394 1.011z"></path></symbol></defs>"##,
);

const MARKERS: &str = concat!(
    r##"<defs><marker id="ID-arrowhead" refX="9" refY="5" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="12" orient="auto"><path d="M 0 0 L 10 5 L 0 10 z"></path></marker></defs>"##,
    r##"<defs><marker id="ID-arrowend" refX="1" refY="5" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="12" orient="auto"><path d="M 10 0 L 0 5 L 10 10 z"></path></marker></defs>"##,
    r##"<defs><marker id="ID-crosshead" markerWidth="15" markerHeight="8" orient="auto" refX="16" refY="4"><path fill="black" stroke="#000000" stroke-width="1px" d="M 9,2 V 6 L16,4 Z" style="stroke-dasharray: 0, 0;"></path><path fill="none" stroke="#000000" stroke-width="1px" d="M 0,1 L 6,7 M 6,1 L 0,7" style="stroke-dasharray: 0, 0;"></path></marker></defs>"##,
    r##"<defs><marker id="ID-filled-head" refX="18" refY="7" markerWidth="20" markerHeight="28" orient="auto"><path d="M 18,7 L9,13 L14,7 L9,1 Z"></path></marker></defs>"##,
);

/// A font as the C4 config describes it.
#[derive(Clone)]
struct Font {
    size: f64,
    family: String,
    weight: String,
}

impl Font {
    fn bold(&self) -> bool {
        is_bold(&self.weight)
    }
}

fn is_bold(weight: &str) -> bool {
    match weight.trim() {
        "bold" | "bolder" => true,
        w => w.parse::<f64>().is_ok_and(|n| n >= 600.0),
    }
}

/// The C4 config values the renderer reads.
struct Conf {
    margin_x: f64,
    margin_y: f64,
    shape_margin: f64,
    shape_padding: f64,
    width: f64,
    next_line_padding_x: f64,
    boundary: Font,
    message: Font,
    wrap: bool,
    use_max_width: bool,
    shapes_in_row: usize,
    boundaries_in_row: usize,
}

/// JavaScript's `parseInt` on a string, `None` for `NaN`.
fn parse_int(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let (sign, digits) = match t.strip_prefix('-') {
        Some(r) => (-1.0, r),
        None => (1.0, t.strip_prefix('+').unwrap_or(t)),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    digits[..end].parse::<f64>().ok().map(|n| sign * n)
}

/// The text of a `Value` as JavaScript would interpolate it.
fn value_string(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.clone()),
        Value::Num(n) => Some(js_num(*n)),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// A measured text of a boundary or relationship (`calcC4ShapeTextWH`).
#[derive(Clone, Default)]
struct Text {
    text: String,
    width: f64,
    height: f64,
    y: f64,
}

impl Text {
    fn new(text: &str) -> Self {
        Text {
            text: text.to_string(),
            ..Text::default()
        }
    }

    fn measure(&mut self, wrap: bool, font: &Font, limit: f64) {
        if self.width != 0.0 {
            return;
        }
        let bold = font.bold();
        if wrap {
            self.text = wrap_label(&self.text, limit, font.size, bold);
            self.width = limit;
            self.height = text_height(&self.text, font.size, bold);
        } else {
            self.width = 0.0;
            self.height = 0.0;
            for l in crate::text::split_breaks(&self.text) {
                self.width = self.width.max(text_width(l, font.size, bold));
                self.height += text_height(l, font.size, bold);
            }
        }
    }
}

/// Mermaid's `wrapLabel`.
fn wrap_label(label: &str, max_width: f64, size: f64, bold: bool) -> String {
    if label.is_empty() || crate::text::has_breaks(label) {
        return label.to_string();
    }
    let words: Vec<&str> = label.split(' ').filter(|w| !w.is_empty()).collect();
    let mut completed: Vec<String> = Vec::new();
    let mut next = String::new();
    for (i, word) in words.iter().enumerate() {
        let word_length = text_width(&format!("{word} "), size, bold);
        let next_length = text_width(&next, size, bold);
        if word_length > max_width {
            // breakString
            let mut current = String::new();
            let chars: Vec<char> = word.chars().collect();
            let mut lines = Vec::new();
            for (j, c) in chars.iter().enumerate() {
                let candidate = format!("{current}{c}");
                if text_width(&candidate, size, bold) >= max_width {
                    if j + 1 == chars.len() {
                        lines.push(candidate);
                    } else {
                        lines.push(format!("{candidate}-"));
                    }
                    current = String::new();
                } else {
                    current = candidate;
                }
            }
            completed.push(next);
            completed.extend(lines);
            next = current;
        } else if next_length + word_length >= max_width {
            completed.push(next);
            next = word.to_string();
        } else if next.is_empty() {
            next = word.to_string();
        } else {
            next = format!("{next} {word}");
        }
        if i + 1 == words.len() {
            completed.push(next.clone());
        }
    }
    completed
        .into_iter()
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("<br/>")
}

/// The unified shape an element is drawn with.
#[derive(Clone, Copy, PartialEq)]
enum NodeShape {
    Rounded,
    Cylinder,
    HCyl,
    Person,
}

fn keyword_shape(v: Option<&String>) -> Option<NodeShape> {
    Some(match v?.to_lowercase().as_str() {
        "person" => NodeShape::Person,
        "box" | "rounded" | "component" => NodeShape::Rounded,
        "cylinder" | "database" | "db" => NodeShape::Cylinder,
        "queue" | "pipe" => NodeShape::HCyl,
        _ => return None,
    })
}

/// How an element was drawn, for its intersection with relationships.
#[derive(Clone)]
enum Outline {
    Rect,
    Cylinder { rx: f64, ry: f64 },
    HCyl { rx: f64, ry: f64 },
    Polygon(Vec<(f64, f64)>),
}

/// A C4 element and its drawing.
struct ShapeData {
    alias: String,
    type_name: String,
    parent: String,
    label: Label,
    label_style: String,
    node_style: String,
    outline: Outline,
    /// Size from the shape's own bounds.
    width: f64,
    height: f64,
    /// Top-left corner on the grid.
    x: f64,
    y: f64,
    /// Markup of the shape element (before the label) and the label transform.
    body: Body,
    label_transform: String,
}

enum Body {
    Rect {
        rx: f64,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Path {
        d: String,
        transform: String,
    },
    Person {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        r: f64,
        cy: f64,
        hr: f64,
    },
}

struct BoundaryData {
    alias: String,
    parent: String,
    label: Text,
    kind_type: Text,
    descr: Text,
    has_type: bool,
    has_descr: bool,
    sprite: bool,
    wrap: bool,
    node_type: bool,
    bg_color: Option<String>,
    border_color: Option<String>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    drawn: bool,
}

#[derive(Clone, Copy, Default)]
struct BoundsData {
    startx: Option<f64>,
    stopx: Option<f64>,
    starty: Option<f64>,
    stopy: Option<f64>,
}

#[derive(Clone, Copy, Default)]
struct Bounds {
    data: BoundsData,
    next: BoundsData,
    cnt: usize,
    width_limit: f64,
}

fn update(slot: &mut Option<f64>, v: f64, max: bool) {
    *slot = Some(match *slot {
        None => v,
        Some(o) if max => v.max(o),
        Some(o) => v.min(o),
    });
}

impl Bounds {
    fn set_data(&mut self, startx: f64, stopx: f64, starty: f64, stopy: f64) {
        self.data.startx = Some(startx);
        self.next.startx = Some(startx);
        self.data.stopx = Some(stopx);
        self.next.stopx = Some(stopx);
        self.data.starty = Some(starty);
        self.next.starty = Some(starty);
        self.data.stopy = Some(stopy);
        self.next.stopy = Some(stopy);
    }

    fn insert(&mut self, s: &mut ShapeData, conf: &Conf) {
        self.cnt += 1;
        let margin = conf.shape_margin;
        let next_stopx = self.next.stopx.unwrap_or(f64::NAN);
        let mut startx = if self.next.startx == self.next.stopx {
            next_stopx + margin
        } else {
            next_stopx + margin * 2.0
        };
        let mut stopx = startx + s.width;
        let mut starty = self.next.starty.unwrap_or(f64::NAN) + margin * 2.0;
        let mut stopy = starty + s.height;
        if startx >= self.width_limit || stopx >= self.width_limit || self.cnt > conf.shapes_in_row
        {
            startx = self.next.startx.unwrap_or(f64::NAN) + margin + conf.next_line_padding_x;
            starty = self.next.stopy.unwrap_or(f64::NAN) + margin * 2.0;
            stopx = startx + s.width;
            self.next.stopx = Some(stopx);
            self.next.starty = self.next.stopy;
            stopy = starty + s.height;
            self.next.stopy = Some(stopy);
            self.cnt = 1;
        }
        s.x = startx;
        s.y = starty;
        for d in [&mut self.data, &mut self.next] {
            update(&mut d.startx, startx, false);
            update(&mut d.starty, starty, false);
            update(&mut d.stopx, stopx, true);
            update(&mut d.stopy, stopy, true);
        }
    }
}

struct Ctx<'a> {
    conf: Conf,
    dom: Dom,
    shapes: Vec<ShapeData>,
    boundaries: Vec<BoundaryData>,
    max_x: f64,
    max_y: f64,
    id: &'a str,
}

/// Renders a C4 diagram to a standalone SVG, as Mermaid 12.3 does.
pub fn render(chart: &C4, options: &RenderOptions) -> String {
    let config = &chart.config;
    let raw = config.raw.as_ref();
    let c4 = |key: &str| raw.and_then(|r| r.path(&format!("c4.{key}")));
    let number = |key: &str, default: f64| c4(key).and_then(Value::as_f64).unwrap_or(default);
    let string = |key: &str, default: &str| {
        c4(key)
            .and_then(value_string)
            .unwrap_or_else(|| default.to_string())
    };
    let font = |prefix: &str, size: f64| Font {
        size: number(&format!("{prefix}FontSize"), size),
        family: string(&format!("{prefix}FontFamily"), DEFAULT_FONT),
        weight: string(&format!("{prefix}FontWeight"), "normal"),
    };
    let conf = Conf {
        margin_x: number("diagramMarginX", 50.0),
        margin_y: number("diagramMarginY", 10.0),
        shape_margin: number("c4ShapeMargin", 50.0),
        shape_padding: number("c4ShapePadding", 20.0),
        width: number("width", 216.0),
        next_line_padding_x: number("nextLinePaddingX", 0.0),
        boundary: font("boundary", 14.0),
        message: font("message", 12.0),
        wrap: c4("wrap").and_then(Value::as_bool).unwrap_or(true),
        use_max_width: c4("useMaxWidth").and_then(Value::as_bool).unwrap_or(true),
        shapes_in_row: chart.layout.shapes_in_row.unwrap_or(4),
        boundaries_in_row: chart.layout.boundaries_in_row.unwrap_or(2),
    };
    // The global `wrap` the parser hands to every element (`autoWrap()`).
    let auto_wrap = raw
        .and_then(|r| r.get("wrap"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let theme = Theme::resolve(config, "c4");
    let id = options.id_prefix.as_str();
    let look = config.look.as_deref().unwrap_or("classic");

    // Stylesheet.
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look,
        svg_id: &svg_id,
    };
    let font_rules = element_font_styles(&|key| c4(key).cloned());
    let diagram_css = fill(STYLES, &style_options, &mut |expr| match expr {
        "elementFontStyles()" => font_rules.clone(),
        e => panic!("c4 style {e}"),
    });
    let css = stylesheet(&style_options, &diagram_css, &user_styles(config));

    let radius = theme
        .get("radius")
        .to_js_string()
        .parse::<f64>()
        .unwrap_or(5.0);

    // Elements.
    let shapes: Vec<ShapeData> = chart
        .elements
        .iter()
        .map(|e| {
            let base = match e.kind {
                ElementKind::Person => "person",
                ElementKind::System => "system",
                ElementKind::Container => "container",
                ElementKind::Component => "component",
            };
            let suffix = match e.shape {
                Shape::Database => "_db",
                Shape::Queue => "_queue",
                _ => "",
            };
            let type_name = format!(
                "{}{base}{suffix}",
                if e.external { "external_" } else { "" }
            );
            build_shape(
                e.alias.clone(),
                type_name,
                e.boundary.clone().unwrap_or_else(|| "global".into()),
                &e.label,
                &e.attributes,
                &conf,
                &|key| c4(key).cloned(),
                radius,
            )
        })
        .collect();

    let mut boundaries = vec![BoundaryData {
        alias: "global".into(),
        parent: String::new(),
        label: Text::new("global"),
        kind_type: Text::new("global"),
        descr: Text::default(),
        has_type: true,
        has_descr: false,
        sprite: false,
        wrap: false,
        node_type: false,
        bg_color: None,
        border_color: None,
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
        drawn: false,
    }];
    for b in &chart.boundaries {
        let ty = b.attributes.get("type").cloned().unwrap_or_default();
        let descr = b.attributes.get("descr").cloned();
        boundaries.push(BoundaryData {
            alias: b.alias.clone(),
            parent: b.boundary.clone().unwrap_or_else(|| "global".into()),
            label: Text::new(&b.label),
            has_type: !ty.is_empty(),
            kind_type: Text::new(&ty),
            has_descr: descr.as_ref().is_some_and(|d| !d.is_empty()),
            descr: Text::new(descr.as_deref().unwrap_or("")),
            sprite: false,
            wrap: auto_wrap,
            node_type: b.kind.is_deployment(),
            bg_color: b.attributes.get("bgColor").cloned(),
            border_color: b.attributes.get("borderColor").cloned(),
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
            drawn: false,
        });
    }

    let mut dom = doc::root(id);
    dom.append_raw(Dom::ROOT, ICONS.replace("ID-", &format!("{id}-")));
    let mut ctx = Ctx {
        conf,
        dom,
        shapes,
        boundaries,
        max_x: 0.0,
        max_y: 0.0,
        id,
    };
    let conf = &ctx.conf;
    let mut screen = Bounds::default();
    screen.set_data(conf.margin_x, conf.margin_x, conf.margin_y, conf.margin_y);
    screen.width_limit = 1280.0;
    ctx.max_x = conf.margin_x;
    ctx.max_y = conf.margin_y;
    let top: Vec<usize> = (0..ctx.boundaries.len())
        .filter(|&i| ctx.boundaries[i].parent.is_empty())
        .collect();
    draw_inside_boundary(&mut ctx, &mut screen, &top);

    ctx.dom
        .append_raw(Dom::ROOT, MARKERS.replace("ID-", &format!("{id}-")));
    draw_rels(&mut ctx, chart, auto_wrap);

    let conf = &ctx.conf;
    let start_x = conf.margin_x;
    let start_y = conf.margin_y;
    let box_height = ctx.max_y - start_y;
    let height = box_height + 2.0 * conf.margin_y;
    let box_width = ctx.max_x - start_x;
    let width = box_width + 2.0 * conf.margin_x;
    let title = chart.title.as_deref().filter(|t| !t.is_empty());
    if let Some(title) = title {
        let t = ctx.dom.append(Dom::ROOT, "text");
        ctx.dom.text(t, title.to_string());
        ctx.dom
            .num(t, "x", box_width / 2.0 - 4.0 * conf.margin_x)
            .num(t, "y", start_y + conf.margin_y);
    }
    let use_max_width = conf.use_max_width;
    let (margin_x, margin_y) = (conf.margin_x, conf.margin_y);
    doc::configure_size(&mut ctx.dom, js_num(height), js_num(width), use_max_width);
    let extra = if title.is_some() { 60.0 } else { 0.0 };
    ctx.dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} -{} {} {}",
            js_num(start_x - margin_x),
            js_num(margin_y + extra),
            js_num(width),
            js_num(height + extra)
        ),
    );
    doc::finish(ctx.dom, id, "c4", None, chart.acc_descr.as_deref(), css)
}

/// `elementFontStyles()`: the per-element-type font rules from the config.
fn element_font_styles(c4: &dyn Fn(&str) -> Option<Value>) -> String {
    let mut rules = Vec::new();
    for ty in ELEMENT_TYPES {
        let mut decls = Vec::new();
        let family = c4(&format!("{ty}FontFamily"))
            .map(|v| value_string(&v).unwrap_or_default())
            .unwrap_or_else(|| DEFAULT_FONT.to_string());
        if !family.is_empty() {
            decls.push(format!("font-family: {family};"));
        }
        match c4(&format!("{ty}FontSize")).unwrap_or(Value::Num(14.0)) {
            Value::Num(n) if n != 0.0 => decls.push(format!("font-size: {}px;", js_num(n))),
            Value::Str(s) if !s.is_empty() => decls.push(format!("font-size: {s};")),
            _ => {}
        }
        let weight = c4(&format!("{ty}FontWeight"))
            .map(|v| value_string(&v).unwrap_or_default())
            .unwrap_or_else(|| "normal".to_string());
        if !weight.is_empty() {
            decls.push(format!("font-weight: {weight};"));
        }
        if !decls.is_empty() {
            rules.push(format!(
                "  .c4-shape.c4-{ty} .label {{ {} }}",
                decls.join(" ")
            ));
        }
    }
    rules.join("\n")
}

/// `styles2String` over the node's inline styles: (label styles, node styles).
fn split_styles(styles: &[String]) -> (String, String) {
    let mut map: Vec<(String, String)> = Vec::new();
    for s in styles {
        let mut parts = s.split(':');
        let key = parts.next().unwrap_or("").trim().to_string();
        let value = parts.next().map(|v| v.trim().to_string());
        let value = value.unwrap_or_else(|| "undefined".into());
        match map.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => map.push((key, value)),
        }
    }
    let label_keys = [
        "color",
        "font-size",
        "font-family",
        "font-weight",
        "font-style",
        "text-decoration",
        "text-align",
        "text-transform",
        "line-height",
        "letter-spacing",
        "word-spacing",
        "text-shadow",
        "text-overflow",
        "white-space",
        "word-wrap",
        "word-break",
        "overflow-wrap",
        "hyphens",
    ];
    let (mut label, mut node) = (Vec::new(), Vec::new());
    for (k, v) in map {
        let s = format!("{k}:{v} !important");
        if label_keys.contains(&k.as_str()) {
            label.push(s);
        } else {
            node.push(s);
        }
    }
    (label.join(";"), node.join(";"))
}

/// Text as `sanitizeText` and `decodeHTMLEntities` leave it in a label.
fn label_text(s: &str) -> String {
    crate::purify::sanitize(s)
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[allow(clippy::too_many_arguments)]
fn build_shape(
    alias: String,
    type_name: String,
    parent: String,
    label: &str,
    attrs: &BTreeMap<String, String>,
    conf: &Conf,
    c4: &dyn Fn(&str) -> Option<Value>,
    radius: f64,
) -> ShapeData {
    let node_shape = keyword_shape(attrs.get("shape"))
        .or_else(|| keyword_shape(attrs.get("sprite")))
        .or_else(|| {
            attrs.get("tags").and_then(|t| {
                t.split(',')
                    .find_map(|tag| keyword_shape(Some(&tag.trim().to_string())))
            })
        })
        .unwrap_or(if type_name.ends_with("person") {
            NodeShape::Person
        } else if type_name.ends_with("_db") {
            NodeShape::Cylinder
        } else if type_name.ends_with("_queue") {
            NodeShape::HCyl
        } else {
            NodeShape::Rounded
        });

    // Element colours.
    let config_color = |what: &str| {
        c4(&format!("{type_name}_{what}_color"))
            .and_then(|v| value_string(&v))
            .filter(|s| !s.is_empty())
            .or_else(|| default_color(&type_name, what).map(str::to_string))
    };
    let mut css = Vec::new();
    if let Some(f) = attrs.get("bgColor").cloned().or_else(|| config_color("bg")) {
        css.push(format!("fill:{f}"));
    }
    if let Some(s) = attrs
        .get("borderColor")
        .cloned()
        .or_else(|| config_color("border"))
    {
        css.push(format!("stroke:{s}"));
    }
    let font_color = attrs
        .get("fontColor")
        .cloned()
        .unwrap_or_else(|| "#FFFFFF".into());
    css.push(format!("color:{font_color}"));
    if node_shape == NodeShape::Rounded {
        css.push("rx:12px".into());
        css.push("ry:12px".into());
    }
    let (label_style, node_style) = split_styles(&css);

    // Stereotype.
    let base = type_name
        .strip_prefix("external_")
        .unwrap_or(&type_name)
        .trim_end_matches("_db")
        .trim_end_matches("_queue");
    let stereotype = match base {
        "person" => "Person".to_string(),
        "system" => "Software System".to_string(),
        "container" => "Container".to_string(),
        "component" => "Component".to_string(),
        b => b.replace('_', " "),
    };
    let techn = if matches!(base, "container" | "component") {
        attrs.get("techn").filter(|t| !t.is_empty())
    } else {
        None
    };
    let stereotype = match techn {
        Some(t) => format!("[{stereotype}: {t}]"),
        None => format!("[{stereotype}]"),
    };

    // Label fonts from the per-type CSS rules.
    let size = match c4(&format!("{type_name}FontSize")) {
        Some(Value::Num(n)) => n,
        Some(Value::Str(s)) => s.trim_end_matches("px").parse().unwrap_or(14.0),
        _ => 14.0,
    };
    let weight_bold = c4(&format!("{type_name}FontWeight"))
        .and_then(|v| value_string(&v))
        .is_some_and(|w| is_bold(&w));
    let mut sections = Vec::new();
    if !label.is_empty() {
        sections.push(("c4-name", label_text(label), size, true));
    }
    sections.push(("c4-type", label_text(&stereotype), size * 0.75, weight_bold));
    if let Some(d) = attrs.get("descr").filter(|d| !d.is_empty()) {
        sections.push(("c4-descr", label_text(d), size * 0.82, weight_bold));
    }

    let padding = conf.shape_padding;
    let node_width = conf.width;
    let wrap_c4 = conf.wrap;
    let lay = |width: f64| {
        let wrap_width = if width != 0.0 {
            (width - 2.0 * padding).max(32.0)
        } else {
            200.0
        };
        c4_label(&sections, if wrap_c4 { wrap_width } else { f64::INFINITY })
    };

    let (label, body, label_transform, width, height, outline);
    match node_shape {
        NodeShape::Rounded => {
            let l = lay(node_width);
            let w = (l.bbox.w + padding * 2.0).max(node_width);
            let h = (l.bbox.h + padding * 2.0).max(0.0);
            body = Body::Rect {
                rx: radius,
                x: -w / 2.0,
                y: -h / 2.0,
                w,
                h,
            };
            label_transform = format!(
                "translate({}, {})",
                js_num(-l.total_width / 2.0),
                js_num(-l.total_height / 2.0)
            );
            width = w;
            height = h;
            outline = Outline::Rect;
            label = l;
        }
        NodeShape::Cylinder => {
            let mut nw = node_width;
            if nw != 0.0 {
                nw = (nw - padding).max(8.0);
            }
            let l = lay(nw);
            let w = nw.max(l.bbox.w) + padding;
            let rx = w / 2.0;
            let ry = rx / (2.5 + w / 50.0);
            let h = l.bbox.h + padding + ry;
            let d = [
                format!("M0,{}", js_num(ry)),
                format!("a{},{} 0,0,0 {},0", js_num(rx), js_num(ry), js_num(w)),
                format!("a{},{} 0,0,0 {},0", js_num(rx), js_num(ry), js_num(-w)),
                format!("l0,{}", js_num(h)),
                format!("a{},{} 0,0,0 {},0", js_num(rx), js_num(ry), js_num(w)),
                format!("l0,{}", js_num(-h)),
            ]
            .join(" ");
            body = Body::Path {
                d,
                transform: format!(
                    "translate({}, {})",
                    js_num(-w / 2.0),
                    js_num(-(h / 2.0 + ry))
                ),
            };
            // The path's bounds, as `getBBox()` reports them.
            let mut path = Path::move_to(0.0, ry);
            path.arc(rx, ry, false, false, w, 0.0);
            path.arc(rx, ry, false, false, -w, 0.0);
            path.line(0.0, h);
            path.arc(rx, ry, false, false, w, 0.0);
            path.line(0.0, -h);
            (_, _, width, height) = path.bounds();
            label_transform = format!(
                "translate({}, {})",
                js_num(-(l.bbox.w / 2.0) - l.bbox.x),
                js_num(-(l.bbox.h / 2.0) + padding / 1.5 - l.bbox.y)
            );
            outline = Outline::Cylinder { rx, ry };
            label = l;
        }
        NodeShape::HCyl => {
            let label_padding = padding / 2.0;
            let mut nw = node_width;
            if nw != 0.0 {
                nw = (nw - label_padding).max(10.0);
            }
            let l = lay(nw);
            let h = l.bbox.h + label_padding;
            let ry = h / 2.0;
            let rx = ry / (2.5 + h / 50.0);
            let w = nw.max(l.bbox.w) + rx + label_padding;
            let d = format!(
                "M0,0\n    a{rx},{ry} 0,0,1 0,{mh}\n    l{w},0\n    a{rx},{ry} 0,0,1 0,{h}\n    M{w},{mh}\n    a{rx},{ry} 0,0,0 0,{h}\n    l{mw},0",
                rx = js_num(rx),
                ry = js_num(ry),
                mh = js_num(-h),
                h = js_num(h),
                w = js_num(w),
                mw = js_num(-w),
            );
            body = Body::Path {
                d,
                transform: format!("translate({}, {} )", js_num(-w / 2.0), js_num(h / 2.0)),
            };
            let mut path = Path::move_to(0.0, 0.0);
            path.arc(rx, ry, false, true, 0.0, -h);
            path.line(w, 0.0);
            path.arc(rx, ry, false, true, 0.0, h);
            path.jump(w, -h);
            path.arc(rx, ry, false, false, 0.0, h);
            path.line(-w, 0.0);
            (_, _, width, height) = path.bounds();
            label_transform = format!(
                "translate({}, {})",
                js_num(-(l.bbox.w / 2.0) - rx - l.bbox.x),
                js_num(-(l.bbox.h / 2.0) - l.bbox.y)
            );
            outline = Outline::HCyl { rx, ry };
            label = l;
        }
        NodeShape::Person => {
            let l = lay(node_width);
            let w = (l.bbox.w + padding * 2.0).max(node_width).max(100.0);
            let head = (w * 0.23).clamp(16.0, 56.0);
            let overlap = head * 0.27;
            let body_height = (l.bbox.h + padding * 2.0).max(0.0);
            let body_radius = (w * 0.177).min(body_height * 0.45);
            let total = body_height + 2.0 * head - overlap;
            let top = -total / 2.0;
            let body_top = top + 2.0 * head - overlap;
            let cy = top + head;
            body = Body::Person {
                x: -w / 2.0,
                y: body_top,
                w,
                h: body_height,
                r: body_radius,
                cy,
                hr: head,
            };
            let rect = Rect32 {
                x: f32r(-w / 2.0),
                y: f32r(body_top),
                w: f32r(w),
                h: f32r(body_height),
            };
            let circle = Rect32 {
                x: f32r(-f32r(head)),
                y: f32r(f32r(cy) - f32r(head)),
                w: f32r(2.0 * f32r(head)),
                h: f32r(2.0 * f32r(head)),
            };
            let b = rect.union(circle);
            width = b.w;
            height = b.h;
            let body_center = body_top + body_height / 2.0;
            label_transform = format!(
                "translate({}, {})",
                js_num(-(l.bbox.w / 2.0) - l.bbox.x),
                js_num(body_center - l.bbox.h / 2.0 - l.bbox.y)
            );
            // The outline the intersection follows.
            let phi =
                (((body_top - cy) / head).min(1.0).browser_asin() * 180.0) / std::f64::consts::PI;
            let mut pts = circle_points(0.0, -cy, head, 24, 180.0 + phi, -phi);
            let bx = -(-w / 2.0 + body_radius);
            pts.extend(circle_points(
                bx,
                -(body_top + body_radius),
                body_radius,
                12,
                90.0,
                0.0,
            ));
            pts.extend(circle_points(
                bx,
                -(total / 2.0 - body_radius),
                body_radius,
                12,
                360.0,
                270.0,
            ));
            let rx = -(w / 2.0 - body_radius);
            pts.extend(circle_points(
                rx,
                -(total / 2.0 - body_radius),
                body_radius,
                12,
                270.0,
                180.0,
            ));
            pts.extend(circle_points(
                rx,
                -(body_top + body_radius),
                body_radius,
                12,
                180.0,
                90.0,
            ));
            outline = Outline::Polygon(pts);
            label = l;
        }
    }
    ShapeData {
        alias,
        type_name,
        parent,
        label,
        label_style,
        node_style,
        outline,
        width,
        height,
        x: 0.0,
        y: 0.0,
        body,
        label_transform,
    }
}

/// Mermaid's `generateCirclePoints`.
fn circle_points(cx: f64, cy: f64, r: f64, n: usize, start: f64, end: f64) -> Vec<(f64, f64)> {
    let s = start * std::f64::consts::PI / 180.0;
    let e = end * std::f64::consts::PI / 180.0;
    let step = (e - s) / (n as f64 - 1.0);
    (0..n)
        .map(|i| {
            let a = s + i as f64 * step;
            (-(cx + r * a.browser_cos()), -(cy + r * a.browser_sin()))
        })
        .collect()
}

fn default_color(type_name: &str, what: &str) -> Option<&'static str> {
    let external = type_name.starts_with("external_");
    let base = type_name.strip_prefix("external_").unwrap_or(type_name);
    let base = base.trim_end_matches("_db").trim_end_matches("_queue");
    Some(match (base, external, what) {
        ("person", false, "bg") => "#08427B",
        ("person", false, _) => "#073B6F",
        ("person", true, "bg") => "#686868",
        ("person", true, _) => "#8A8A8A",
        ("system", false, "bg") => "#1168BD",
        ("system", false, _) => "#3C7FC0",
        ("system", true, "bg") => "#999999",
        ("system", true, _) => "#8A8A8A",
        ("container", false, "bg") => "#438DD5",
        ("container", false, _) => "#3C7FC0",
        ("container", true, "bg") => "#B3B3B3",
        ("container", true, _) => "#A6A6A6",
        ("component", false, "bg") => "#85BBF0",
        ("component", false, _) => "#78A8D8",
        ("component", true, "bg") => "#CCCCCC",
        ("component", true, _) => "#BFBFBF",
        _ => return None,
    })
}

/// Mermaid's `drawInsideBoundary`.
fn draw_inside_boundary(ctx: &mut Ctx, parent: &mut Bounds, current: &[usize]) {
    let mut bounds = Bounds {
        width_limit: parent.width_limit / (ctx.conf.boundaries_in_row.min(current.len()) as f64),
        ..Bounds::default()
    };
    for (i, &bi) in current.iter().enumerate() {
        let conf = &ctx.conf;
        let b = &mut ctx.boundaries[bi];
        let mut y = 0.0;
        if b.sprite {
            y = 48.0;
        }
        let wrap = b.wrap && conf.wrap;
        let mut label_font = conf.boundary.clone();
        label_font.size += 2.0;
        label_font.weight = "bold".into();
        b.label.measure(wrap, &label_font, bounds.width_limit);
        b.label.y = y + 8.0;
        y = b.label.y + b.label.height;
        if b.has_type {
            b.kind_type.text = format!("[{}]", b.kind_type.text);
            b.kind_type
                .measure(wrap, &conf.boundary, bounds.width_limit);
            b.kind_type.y = y + 5.0;
            y = b.kind_type.y + b.kind_type.height;
        }
        if b.has_descr {
            let mut f = conf.boundary.clone();
            f.size -= 2.0;
            b.descr.measure(wrap, &f, bounds.width_limit);
            b.descr.y = y + 20.0;
            y = b.descr.y + b.descr.height;
        }
        if i == 0 || i % conf.boundaries_in_row == 0 {
            let x = parent.data.startx.unwrap_or(f64::NAN) + conf.margin_x;
            let y = parent.data.stopy.unwrap_or(f64::NAN) + conf.margin_y + y;
            bounds.set_data(x, x, y, y);
        } else {
            let x = if bounds.data.stopx != bounds.data.startx {
                bounds.data.stopx.unwrap_or(f64::NAN) + conf.margin_x
            } else {
                bounds.data.startx.unwrap_or(f64::NAN)
            };
            let y = bounds.data.starty.unwrap_or(f64::NAN);
            bounds.set_data(x, x, y, y);
        }
        bounds.cnt = 0;
        let alias = b.alias.clone();
        let members: Vec<usize> = (0..ctx.shapes.len())
            .filter(|&s| ctx.shapes[s].parent == alias)
            .collect();
        if !members.is_empty() {
            for &s in &members {
                bounds.insert(&mut ctx.shapes[s], &ctx.conf);
            }
            for &s in &members {
                draw_shape(&mut ctx.dom, &ctx.shapes[s], ctx.id);
            }
            bounds.data.stopx = bounds.data.stopx.map(|v| v + ctx.conf.shape_margin);
            bounds.data.stopy = bounds.data.stopy.map(|v| v + ctx.conf.shape_margin);
        }
        let nested: Vec<usize> = (0..ctx.boundaries.len())
            .filter(|&n| ctx.boundaries[n].parent == alias)
            .collect();
        if !nested.is_empty() {
            draw_inside_boundary(ctx, &mut bounds, &nested);
        }
        if alias != "global" {
            draw_boundary(ctx, bi, &bounds);
        }
        let m = ctx.conf.shape_margin;
        parent.data.stopy = Some(
            (bounds.data.stopy.unwrap_or(f64::NAN) + m).max(parent.data.stopy.unwrap_or(f64::NAN)),
        );
        parent.data.stopx = Some(
            (bounds.data.stopx.unwrap_or(f64::NAN) + m).max(parent.data.stopx.unwrap_or(f64::NAN)),
        );
        ctx.max_x = ctx.max_x.max(parent.data.stopx.unwrap_or(f64::NAN));
        ctx.max_y = ctx.max_y.max(parent.data.stopy.unwrap_or(f64::NAN));
    }
}

fn draw_shape(dom: &mut Dom, s: &ShapeData, id: &str) {
    let g = dom.append(Dom::ROOT, "g");
    dom.attr(
        g,
        "transform",
        format!(
            "translate({}, {})",
            js_num(s.x + s.width / 2.0),
            js_num(s.y + s.height / 2.0)
        ),
    );
    let node = dom.append(g, "g");
    let mut class = format!("node c4-shape c4-{}", s.type_name);
    if s.type_name.starts_with("external_") {
        class.push_str(" c4-external");
    }
    dom.attr(node, "class", class)
        .attr(node, "id", format!("{id}-{}", s.alias));
    match &s.body {
        Body::Rect { rx, x, y, w, h } => {
            let r = dom.append(node, "rect");
            dom.attr(r, "class", "basic label-container")
                .attr(r, "style", s.node_style.clone())
                .num(r, "rx", *rx)
                .num(r, "ry", *rx)
                .num(r, "x", *x)
                .num(r, "y", *y)
                .num(r, "width", *w)
                .num(r, "height", *h);
        }
        Body::Path { d, transform } => {
            let p = dom.append(node, "path");
            dom.attr(p, "d", d.clone())
                .attr(p, "class", "basic label-container outer-path")
                .attr(p, "style", s.node_style.clone())
                .attr(p, "transform", transform.clone());
        }
        Body::Person {
            x,
            y,
            w,
            h,
            r,
            cy,
            hr,
        } => {
            let grp = dom.append(node, "g");
            dom.attr(grp, "class", "basic label-container");
            let rect = dom.append(grp, "rect");
            dom.num(rect, "x", *x)
                .num(rect, "y", *y)
                .num(rect, "width", *w)
                .num(rect, "height", *h)
                .num(rect, "rx", *r)
                .num(rect, "ry", *r)
                .attr(rect, "style", s.node_style.clone());
            let c = dom.append(grp, "circle");
            dom.attr(c, "cx", "0")
                .num(c, "cy", *cy)
                .num(c, "r", *hr)
                .attr(c, "style", s.node_style.clone());
        }
    }
    let label = dom.append(node, "g");
    dom.attr(label, "class", "label")
        .attr(label, "style", s.label_style.clone())
        .attr(label, "transform", s.label_transform.clone());
    dom.append(label, "rect");
    let text_style = s.label_style.replace("color:", "fill:");
    for section in &s.label.sections {
        let sg = dom.append(label, "g");
        dom.attr(sg, "class", section.class).attr(
            sg,
            "transform",
            format!("translate({}, {})", js_num(section.tx), js_num(section.ty)),
        );
        let lg = dom.append(sg, "g");
        let bg = dom.append(lg, "rect");
        dom.attr(bg, "class", "background")
            .attr(bg, "style", "stroke: none");
        let t = dom.append(lg, "text");
        dom.attr(t, "y", "-10.1")
            .attr(t, "style", text_style.clone());
        for (i, words) in section.lines.iter().enumerate() {
            let ot = dom.append(t, "tspan");
            dom.attr(ot, "class", "text-outer-tspan row")
                .attr(ot, "x", "0")
                .attr(ot, "y", format!("{}em", js_num(i as f64 * 1.1 - 0.1)))
                .attr(ot, "dy", "1.1em")
                .attr(ot, "text-anchor", "middle");
            for run in tspans(words) {
                let it = dom.append(ot, "tspan");
                dom.attr(it, "class", "text-inner-tspan").text(it, run);
            }
        }
    }
}

/// svgDraw's `drawBoundary`.
fn draw_boundary(ctx: &mut Ctx, bi: usize, bounds: &Bounds) {
    let conf = &ctx.conf;
    let b = &mut ctx.boundaries[bi];
    let startx = bounds.data.startx.unwrap_or(f64::NAN);
    let starty = bounds.data.starty.unwrap_or(f64::NAN);
    b.x = startx;
    b.y = starty;
    b.width = bounds.data.stopx.unwrap_or(f64::NAN) - startx;
    b.height = bounds.data.stopy.unwrap_or(f64::NAN) - starty;
    b.drawn = true;
    let mut label_font = conf.boundary.clone();
    label_font.size += 2.0;
    label_font.weight = "bold".into();
    let limit = text_width(&b.label.text, label_font.size, true);
    b.label.measure(b.wrap && conf.wrap, &label_font, limit);

    let dom = &mut ctx.dom;
    let g = dom.append(Dom::ROOT, "g");
    let r = dom.append(g, "rect");
    dom.num(r, "x", b.x)
        .num(r, "y", b.y)
        .attr(
            r,
            "fill",
            b.bg_color.clone().unwrap_or_else(|| "none".into()),
        )
        .attr(
            r,
            "stroke",
            b.border_color.clone().unwrap_or_else(|| "#444444".into()),
        )
        .num(r, "width", b.width)
        .num(r, "height", b.height)
        .attr(r, "rx", "2.5")
        .attr(r, "ry", "2.5")
        .attr(r, "stroke-width", "1");
    if !b.node_type {
        dom.attr(r, "stroke-dasharray", "7.0,7.0");
    }
    let fill = [("fill", "#444444".to_string())];
    by_tspan(
        dom,
        g,
        &b.label.text,
        b.x,
        b.y + b.label.y,
        b.width,
        &fill,
        &label_font,
    );
    if b.has_type {
        by_tspan(
            dom,
            g,
            &b.kind_type.text,
            b.x,
            b.y + b.kind_type.y,
            b.width,
            &fill,
            &conf.boundary,
        );
    }
    if b.has_descr {
        let mut f = conf.boundary.clone();
        f.size -= 2.0;
        by_tspan(
            dom,
            g,
            &b.descr.text,
            b.x,
            b.y + b.descr.y,
            b.width,
            &fill,
            &f,
        );
    }
}

/// svgDraw's `byTspan` text placement.
#[allow(clippy::too_many_arguments)]
fn by_tspan(
    dom: &mut Dom,
    parent: NodeId,
    content: &str,
    x: f64,
    y: f64,
    width: f64,
    attrs: &[(&'static str, String)],
    font: &Font,
) {
    let lines = crate::text::split_breaks(content);
    let n = lines.len() as f64;
    for (i, l) in lines.iter().enumerate() {
        let dy = i as f64 * font.size - (font.size * (n - 1.0)) / 2.0;
        let t = dom.append(parent, "text");
        dom.num(t, "x", x + width / 2.0)
            .num(t, "y", y)
            .style(t, "text-anchor", "middle")
            .attr(t, "dominant-baseline", "middle")
            .style(t, "font-size", &format!("{}px", js_num(font.size)))
            .style(t, "font-weight", &font.weight)
            .style(t, "font-family", &font.family);
        let ts = dom.append(t, "tspan");
        dom.num(ts, "dy", dy).text(ts, l.to_string()).attr(
            ts,
            "alignment-baseline",
            "mathematical",
        );
        for (k, v) in attrs {
            dom.attr(t, k, v.clone());
        }
    }
}

/// Where a relationship meets an element or boundary drawn around `center`.
fn intersect(ctx: &Ctx, alias: &str, point: (f64, f64)) -> Option<(f64, f64)> {
    if let Some(s) = ctx.shapes.iter().find(|s| s.alias == alias) {
        let (cx, cy) = (s.x + s.width / 2.0, s.y + s.height / 2.0);
        let rect = intersect_rect(cx, cy, s.width, s.height, point);
        return Some(match &s.outline {
            Outline::Rect => rect,
            Outline::Cylinder { rx, ry } => {
                let mut pos = rect;
                let x = pos.0 - cx;
                if *rx != 0.0
                    && (x.abs() < s.width / 2.0
                        || (x.abs() == s.width / 2.0 && (pos.1 - cy).abs() > s.height / 2.0 - ry))
                {
                    let mut y = ry * ry * (1.0 - (x * x) / (rx * rx));
                    if y > 0.0 {
                        y = y.sqrt();
                    }
                    y = ry - y;
                    if point.1 - cy > 0.0 {
                        y = -y;
                    }
                    pos.1 += y;
                }
                pos
            }
            Outline::HCyl { rx, ry } => {
                let mut pos = rect;
                let y = pos.1 - cy;
                if *ry != 0.0
                    && (y.abs() < s.height / 2.0
                        || (y.abs() == s.height / 2.0 && (pos.0 - cx).abs() > s.width / 2.0 - rx))
                {
                    let mut x = rx * rx * (1.0 - (y * y) / (ry * ry));
                    if x != 0.0 {
                        x = x.abs().sqrt();
                    }
                    x = rx - x;
                    if point.0 - cx > 0.0 {
                        x = -x;
                    }
                    pos.0 += x;
                }
                pos
            }
            Outline::Polygon(pts) => intersect_polygon(cx, cy, s.width, s.height, pts, point),
        });
    }
    let b = ctx.boundaries.iter().find(|b| b.alias == alias)?;
    if !b.drawn {
        return None;
    }
    Some(intersect_rect(
        b.x + b.width / 2.0,
        b.y + b.height / 2.0,
        b.width,
        b.height,
        point,
    ))
}

fn center(ctx: &Ctx, alias: &str) -> Option<(f64, f64)> {
    if let Some(s) = ctx.shapes.iter().find(|s| s.alias == alias) {
        return Some((s.x + s.width / 2.0, s.y + s.height / 2.0));
    }
    let b = ctx.boundaries.iter().find(|b| b.alias == alias)?;
    Some((b.x + b.width / 2.0, b.y + b.height / 2.0))
}

/// Mermaid's `intersectRect`.
fn intersect_rect(x: f64, y: f64, width: f64, height: f64, p: (f64, f64)) -> (f64, f64) {
    let dx = p.0 - x;
    let dy = p.1 - y;
    let mut w = width / 2.0;
    let mut h = height / 2.0;
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { (h * dx) / dy };
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { (w * dy) / dx };
    }
    (x + sx, y + sy)
}

/// Mermaid's `intersectPolygon`.
fn intersect_polygon(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    pts: &[(f64, f64)],
    point: (f64, f64),
) -> (f64, f64) {
    let min_x = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let left = x - width / 2.0 - min_x;
    let top = y - height / 2.0 - min_y;
    let mut hits = Vec::new();
    for i in 0..pts.len() {
        let p1 = pts[i];
        let p2 = pts[if i < pts.len() - 1 { i + 1 } else { 0 }];
        if let Some(h) = intersect_line(
            (x, y),
            point,
            (left + p1.0, top + p1.1),
            (left + p2.0, top + p2.1),
        ) {
            hits.push(h);
        }
    }
    if hits.is_empty() {
        return (x, y);
    }
    let dist = |p: &(f64, f64)| ((p.0 - point.0).powi(2) + (p.1 - point.1).powi(2)).sqrt();
    hits.sort_by(|a, b| {
        dist(a)
            .partial_cmp(&dist(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits[0]
}

/// Mermaid's `intersectLine`.
fn intersect_line(
    p1: (f64, f64),
    p2: (f64, f64),
    q1: (f64, f64),
    q2: (f64, f64),
) -> Option<(f64, f64)> {
    let a1 = p2.1 - p1.1;
    let b1 = p1.0 - p2.0;
    let c1 = p2.0 * p1.1 - p1.0 * p2.1;
    let r3 = a1 * q1.0 + b1 * q1.1 + c1;
    let r4 = a1 * q2.0 + b1 * q2.1 + c1;
    if r3 != 0.0 && r4 != 0.0 && r3 * r4 > 0.0 {
        return None;
    }
    let a2 = q2.1 - q1.1;
    let b2 = q1.0 - q2.0;
    let c2 = q2.0 * q1.1 - q1.0 * q2.1;
    let r1 = a2 * p1.0 + b2 * p1.1 + c2;
    let r2 = a2 * p2.0 + b2 * p2.1 + c2;
    if r1.abs() < 1e-6 && r2.abs() < 1e-6 && r1 * r2 > 0.0 {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    Some(((b1 * c2 - b2 * c1) / denom, (a2 * c1 - a1 * c2) / denom))
}

/// Mermaid's `drawRels` (renderer and svgDraw).
fn draw_rels(ctx: &mut Ctx, chart: &C4, auto_wrap: bool) {
    struct Rel {
        kind: RelationshipKind,
        label: Text,
        techn: Text,
        start: (f64, f64),
        end: (f64, f64),
        text_color: String,
        line_color: String,
        offset_x: f64,
        offset_y: f64,
    }
    let mut rels = Vec::new();
    for (i, r) in chart.relationships.iter().enumerate() {
        let wrap = auto_wrap && ctx.conf.wrap;
        let font = &ctx.conf.message;
        let mut text = r.label.clone();
        if chart.kind == Kind::Dynamic {
            text = format!("{}: {text}", i + 1);
        }
        let mut label = Text::new(&text);
        let limit = text_width(&label.text, font.size, font.bold());
        label.measure(wrap, font, limit);
        let mut techn = Text::new(r.attributes.get("techn").map_or("", String::as_str));
        if !techn.text.is_empty() {
            let limit = text_width(&techn.text, font.size, font.bold());
            techn.measure(wrap, font, limit);
        }
        let (Some(from_c), Some(to_c)) = (center(ctx, &r.from), center(ctx, &r.to)) else {
            continue;
        };
        let (Some(start), Some(end)) =
            (intersect(ctx, &r.from, to_c), intersect(ctx, &r.to, from_c))
        else {
            continue;
        };
        let offset = |key: &str| {
            r.attributes
                .get(key)
                .filter(|v| !v.is_empty())
                .map_or(0.0, |v| parse_int(v).unwrap_or(f64::NAN))
        };
        rels.push(Rel {
            kind: r.kind,
            label,
            techn,
            start,
            end,
            text_color: r
                .attributes
                .get("textColor")
                .cloned()
                .unwrap_or_else(|| "#444444".into()),
            line_color: r
                .attributes
                .get("lineColor")
                .cloned()
                .unwrap_or_else(|| "#444444".into()),
            offset_x: offset("offsetX"),
            offset_y: offset("offsetY"),
        });
    }
    let id = ctx.id;
    let font = ctx.conf.message.clone();
    let dom = &mut ctx.dom;
    let g = dom.append(Dom::ROOT, "g");
    for (i, rel) in rels.iter().enumerate() {
        let (s, e) = (rel.start, rel.end);
        let back = rel.kind == RelationshipKind::Back;
        let both = rel.kind == RelationshipKind::Both;
        let l;
        if i == 0 {
            l = dom.append(g, "line");
            dom.num(l, "x1", s.0)
                .num(l, "y1", s.1)
                .num(l, "x2", e.0)
                .num(l, "y2", e.1)
                .attr(l, "stroke-width", "1")
                .attr(l, "stroke", rel.line_color.clone())
                .style(l, "fill", "none");
        } else {
            l = dom.append(g, "path");
            let cx = s.0 + (e.0 - s.0) / 2.0 - (e.0 - s.0) / 4.0;
            let cy = s.1 + (e.1 - s.1) / 2.0;
            dom.attr(l, "fill", "none")
                .attr(l, "stroke-width", "1")
                .attr(l, "stroke", rel.line_color.clone())
                .attr(
                    l,
                    "d",
                    format!(
                        "M{},{} Q{},{} {},{}",
                        js_num(s.0),
                        js_num(s.1),
                        js_num(cx),
                        js_num(cy),
                        js_num(e.0),
                        js_num(e.1)
                    ),
                );
        }
        if !back {
            dom.attr(l, "marker-end", format!("url(#{id}-arrowhead)"));
        }
        if both || back {
            dom.attr(l, "marker-start", format!("url(#{id}-arrowend)"));
        }
        let x = s.0.min(e.0) + (e.0 - s.0).abs() / 2.0 + rel.offset_x;
        let y = s.1.min(e.1) + (e.1 - s.1).abs() / 2.0 + rel.offset_y;
        by_tspan(
            dom,
            g,
            &rel.label.text,
            x,
            y,
            rel.label.width,
            &[("fill", rel.text_color.clone())],
            &font,
        );
        if !rel.techn.text.is_empty() {
            by_tspan(
                dom,
                g,
                &format!("[{}]", rel.techn.text),
                x,
                y + font.size + 5.0,
                rel.label.width.max(rel.techn.width),
                &[
                    ("fill", rel.text_color.clone()),
                    ("font-style", "italic".into()),
                ],
                &font,
            );
        }
    }
}
