//! Measures a usecase model and lays it out.
//!
//! Ports `src/config.ts` (`usecaseLayoutConfig`, `fontWeight`), `src/layout/prepare.ts`,
//! `sizing.ts`, `src/ascii/sizing.ts` and `metrics.ts`, `layout.ts`, `notes.ts` (`placeNotes`),
//! `clip.ts` (`clipToOvals`), `actor-ends.ts` and `curve.ts` of `@mermaid-js/diagram-usecase`.

use std::collections::HashMap;

use super::UsecaseModel;
use crate::usecase::{Marker, NodeKind, RelationshipKind};
use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::layout::layered;
use crate::v13::core::layout::title_ladder::layout_titles;
use crate::v13::core::layout::types::{
    Dir, EdgeCurve, EdgeRouting, LayoutGraph, LayoutGroup, LayoutModel, LayoutNode, LayoutSpacing,
    LayoutWarning, RoutePoint, Sides4, Size,
};
use crate::v13::core::layout::units::UnitProfile;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::{check_style, join_style, CheckedStyle};
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::font_size::font_size_px;
use crate::v13::core::text::{
    label_source, layout_label, style, FontKey, LabelOptions, MeasuredLabel,
};
use crate::v13::plugins::jsnum::string_to_number;
use crate::v13::shared::config::readers::numeric_value;
use crate::v13::shared::layout::graph::{
    clip_segment, graph_spacing, grown_box, labelled_edge, sideways,
};
use crate::v13::shared::layout::pin::{with_config_pins, with_placement_keys};
use crate::v13::shared::layout::symbol_end::{ends_on_symbols, rect_polygon};
use crate::v13::shared::svg::route::{curve_routing, resolve_curve};

/// `FONT_WEIGHT`.
pub(crate) const NORMAL: f64 = 400.0;
const BOLD: f64 = 700.0;
/// `MAX_LENGTH`.
const MAX_LENGTH: f64 = 1e4;

/// `PX.actor`.
pub(crate) const GLYPH_WIDTH: f64 = 56.0;
pub(crate) const GLYPH_HEIGHT: f64 = 72.0;
const LABEL_GAP: f64 = 8.0;
const STEREOTYPE_GAP: f64 = 2.0;
const ACTOR_PAD: f64 = 10.0;
/// `PX.ellipse`.
const OVAL_INSET: f64 = 20.0;
const BUSINESS_GAP: f64 = 2.0;
/// `PX.note.pad`.
const NOTE_PAD: f64 = 10.0;
/// `PX.json`.
const CELL_PAD_X: f64 = 8.0;
const CELL_PAD_Y: f64 = 4.0;
const JSON_BORDER: f64 = 1.0;
const CELL_WRAP: f64 = 200.0;
/// `PX.boundary`.
const BOUNDARY_PAD: f64 = 20.0;
const TAB_PAD: f64 = 10.0;
const TAB_WIDTH_PAD: f64 = 20.0;
const TAB_MIN: f64 = 80.0;
const TITLE_WRAP: f64 = 200.0;
/// `PX.edgeFontSize`.
const EDGE_FONT_SIZE: f64 = 10.0;

/// `Sizing`: the lengths a usecase diagram is measured with, in px or in cells.
struct Sizing {
    quotes: (&'static str, &'static str),
    wrap: f64,
    min_width: f64,
    title_wrap: f64,
    cell_wrap: f64,
    glyph: (f64, f64),
    label_gap: f64,
    stereotype_gap: f64,
    actor_pad: f64,
    oval_pad: (f64, f64),
    rect_pad: (f64, f64),
    business_gap: f64,
    min_block_height: f64,
    note_pad: (f64, f64),
    json_pad: (f64, f64),
    /// The rule between a JSON table's title and rows and its columns' divider.
    json_rule: f64,
    /// Whether a package's title is a tab.
    tabs: bool,
    /// The boundary's padding, and over a title.
    frame: (f64, f64),
}

/// A length set to other than its default (`UsecaseLayoutConfig.set`).
fn authored(value: f64, default: f64) -> Option<f64> {
    (value != default).then_some(value)
}

impl Sizing {
    fn new(config: &UsecaseConfig, units: &UnitProfile, ascii: bool) -> Sizing {
        let b = &units.builder;
        if units.cells {
            // Inside a border cell on each side.
            let pad = (1.0 + b.node_pad.0, 1.0 + b.node_pad.1);
            return Sizing {
                quotes: if ascii { ("<<", ">>") } else { ("«", "»") },
                wrap: authored(config.wrapping_width, 120.0)
                    .map_or(b.wrap_width, |px| units.x_from_px(px, 1.0)),
                min_width: authored(config.min_node_width, 120.0)
                    .map_or(0.0, |px| units.x_from_px(px, 0.0)),
                title_wrap: f64::INFINITY,
                cell_wrap: b.wrap_width,
                glyph: (3.0, 3.0),
                label_gap: 0.0,
                stereotype_gap: 0.0,
                actor_pad: 0.0,
                oval_pad: pad,
                rect_pad: pad,
                business_gap: 0.0,
                min_block_height: 1.0,
                note_pad: pad,
                json_pad: b.node_pad,
                json_rule: 1.0,
                tabs: false,
                frame: (b.group_pad, b.title_pad),
            };
        }
        Sizing {
            quotes: ("«", "»"),
            wrap: config.wrapping_width,
            min_width: config.min_node_width,
            title_wrap: TITLE_WRAP,
            cell_wrap: CELL_WRAP,
            glyph: (GLYPH_WIDTH, GLYPH_HEIGHT),
            label_gap: LABEL_GAP,
            stereotype_gap: STEREOTYPE_GAP,
            actor_pad: ACTOR_PAD,
            oval_pad: (OVAL_INSET, OVAL_INSET),
            rect_pad: b.node_pad,
            business_gap: BUSINESS_GAP,
            min_block_height: 0.0,
            note_pad: (NOTE_PAD, NOTE_PAD),
            json_pad: (CELL_PAD_X, CELL_PAD_Y),
            json_rule: 0.0,
            tabs: true,
            frame: (BOUNDARY_PAD, BOUNDARY_PAD),
        }
    }
}

/// A config font: `family` unset means the theme's.
#[derive(Debug, Clone)]
pub(crate) struct ConfigFont {
    family: Option<String>,
    size: f64,
    weight: f64,
}

/// `UsecaseLayoutConfig`.
#[derive(Debug, Clone)]
pub(crate) struct UsecaseConfig {
    pub wrapping_width: f64,
    pub min_node_width: f64,
    pub node_spacing: f64,
    pub rank_spacing: f64,
    pub diagram_padding: f64,
    actor_font: ConfigFont,
    usecase_font: ConfigFont,
    /// `colorScheme: rotate`.
    pub rotate: bool,
    pub use_max_width: bool,
}

/// `fontWeight`: a CSS weight as the number a label is measured with.
fn font_weight(value: &str) -> Option<f64> {
    match value {
        "bold" | "bolder" => Some(BOLD),
        "normal" | "lighter" => Some(NORMAL),
        _ => {
            let n = string_to_number(value);
            (n.fract() == 0.0 && n.is_finite() && n > 0.0).then_some(n)
        }
    }
}

/// The schema's weight pattern.
fn weight_pattern(s: &str) -> bool {
    matches!(
        s,
        "normal" | "bold" | "bolder" | "lighter" | "inherit" | "initial" | "revert" | "unset"
    ) || (!s.is_empty()
        && s.len() <= 4
        && s.bytes().all(|b| b.is_ascii_digit())
        && s.as_bytes()[0] != b'0')
}

/// `usecaseLayoutConfig`.
pub(crate) fn usecase_config(section: Option<&Map>) -> UsecaseConfig {
    let get = |key: &str| section.and_then(|s| s.get(key));
    let length = |key: &str, fallback: f64, min: f64| match get(key) {
        None => fallback,
        Some(v) => match numeric_value(Some(v)) {
            Some(n) if n.is_finite() && n >= min && n < MAX_LENGTH => n,
            _ => fallback,
        },
    };
    let font = |prefix: &str, size: f64| {
        let family = match get(&format!("{prefix}FontFamily")) {
            Some(Value::Str(f)) if !js_trim(f).is_empty() => {
                check_style(&[format!("font-family:{f}")], false)
                    .text_get("font-family")
                    .map(str::to_string)
            }
            _ => None,
        };
        let weight = match get(&format!("{prefix}FontWeight")) {
            Some(Value::Num(n)) => {
                let t = crate::v13::core::svg::escape::js_number(*n);
                if weight_pattern(&t) {
                    font_weight(&t).unwrap_or(NORMAL)
                } else {
                    NORMAL
                }
            }
            Some(Value::Str(t)) if weight_pattern(t) => font_weight(t).unwrap_or(NORMAL),
            _ => NORMAL,
        };
        ConfigFont {
            family,
            size: length(&format!("{prefix}FontSize"), size, 1.0),
            weight,
        }
    };
    UsecaseConfig {
        wrapping_width: length("wrappingWidth", 120.0, 0.0),
        min_node_width: length("minNodeWidth", 120.0, 0.0),
        node_spacing: length("nodeSpacing", 50.0, 0.0),
        rank_spacing: length("rankSpacing", 50.0, 0.0),
        diagram_padding: length("diagramPadding", 20.0, 0.0),
        actor_font: font("actor", 14.0),
        usecase_font: font("usecase", 12.0),
        rotate: matches!(get("colorScheme"), Some(Value::Str(s)) if s == "rotate"),
        use_max_width: !matches!(get("useMaxWidth"), Some(Value::Bool(false))),
    }
}

/// The markers at an end: `MarkerType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarkerType {
    None,
    Point,
    Circle,
    Cross,
    Extension,
}

impl MarkerType {
    pub(crate) fn name(self) -> &'static str {
        match self {
            MarkerType::None => "none",
            MarkerType::Point => "point",
            MarkerType::Circle => "circle",
            MarkerType::Cross => "cross",
            MarkerType::Extension => "extension",
        }
    }
}

fn marker_of(m: Option<Marker>) -> MarkerType {
    match m {
        None => MarkerType::None,
        Some(Marker::Point) => MarkerType::Point,
        Some(Marker::Circle) => MarkerType::Circle,
        Some(Marker::Cross) => MarkerType::Cross,
        Some(Marker::Extension) => MarkerType::Extension,
    }
}

/// What a node view draws.
#[derive(Debug)]
pub(crate) enum ViewKind {
    Actor {
        label: MeasuredLabel,
        stereotype: Option<MeasuredLabel>,
        glyph_top: f64,
        stereotype_top: f64,
        label_top: f64,
    },
    UseCase {
        ellipse: bool,
        label: MeasuredLabel,
        stereotype: Option<MeasuredLabel>,
        stereotype_gap: f64,
        block: Size,
    },
    Note {
        label: MeasuredLabel,
        /// Model index of the target.
        target: usize,
    },
    Json {
        title: MeasuredLabel,
        title_height: f64,
        key_width: f64,
        value_width: f64,
        rows: Vec<JsonRowView>,
    },
}

#[derive(Debug)]
pub(crate) struct JsonRowView {
    pub key: MeasuredLabel,
    pub value: MeasuredLabel,
    pub top: f64,
    pub height: f64,
}

/// A node view (`UsecaseNodeView`).
#[derive(Debug)]
pub(crate) struct NodeView {
    /// Index into the model's nodes.
    pub node: usize,
    pub width: f64,
    pub height: f64,
    /// Index into [`Prepared::styles`].
    pub style: usize,
    pub font: FontKey,
    pub parent: Option<usize>,
    pub kind: ViewKind,
}

impl NodeView {
    pub(crate) fn is_oval(&self) -> bool {
        matches!(self.kind, ViewKind::UseCase { ellipse: true, .. })
    }
}

/// `BoundaryView`.
#[derive(Debug)]
pub(crate) struct BoundaryView {
    pub label: MeasuredLabel,
    pub style: usize,
    pub font: FontKey,
    pub tab: Option<Size>,
}

/// `UsecaseEdgeView`.
#[derive(Debug)]
pub(crate) struct EdgeView {
    /// Layout id: the relationship's AST id, or `<note AST id>-edge`.
    pub id: String,
    /// The relationship's index, or `None` for a note's line.
    pub relation: Option<usize>,
    /// The note's model index, for a note's line.
    pub note: Option<usize>,
    /// Layout ids of the ends.
    pub source: String,
    pub target: String,
    pub dotted: bool,
    pub start: MarkerType,
    pub end: MarkerType,
    pub style: usize,
    pub label: Option<MeasuredLabel>,
    pub font: FontKey,
}

/// `UsecasePrepared` with the laid-out model.
pub(crate) struct Prepared {
    pub config: UsecaseConfig,
    pub curve: EdgeCurve,
    /// By layout id, in graph order (actors, use cases, notes, JSON tables).
    pub nodes: Vec<(String, NodeView)>,
    pub boundaries: Vec<BoundaryView>,
    pub edges: Vec<EdgeView>,
    pub styles: Vec<CheckedStyle>,
    pub title: Option<MeasuredLabel>,
    pub layout: LayoutModel,
    /// Model id → model index, for actors, use cases and JSON tables.
    pub index_of: HashMap<String, usize>,
    /// The graph the engine laid out.
    pub graph: LayoutGraph,
}

/// `styleCache` with `default` first.
struct Styles<'a> {
    defs: &'a std::collections::BTreeMap<String, Vec<String>>,
    list: Vec<CheckedStyle>,
    index: HashMap<String, usize>,
}

impl Styles<'_> {
    fn add(&self, decls: &mut Vec<String>, name: &str) {
        if let Some(def) = self.defs.get(name) {
            for s in join_style(def) {
                decls.push(js_trim(&s).to_string());
            }
        }
    }

    fn of(&mut self, classes: &[String], own: &[String]) -> usize {
        let mut decls = Vec::new();
        self.add(&mut decls, "default");
        if !self.defs.is_empty() {
            for c in classes {
                self.add(&mut decls, c);
            }
        }
        for s in join_style(own) {
            decls.push(js_trim(&s).to_string());
        }
        let key = decls.join(";");
        if let Some(&i) = self.index.get(&key) {
            return i;
        }
        let i = self.list.len();
        self.list.push(check_style(&decls, true));
        self.index.insert(key, i);
        i
    }
}

/// How a label is read: `Some(markdown)` through the label rule, `None` as written.
type LabelType = Option<bool>;

struct Measure<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    always: bool,
}

impl Measure<'_, '_> {
    /// `measure.font`: `font` with the style's size and weight.
    fn font(&self, font: &FontKey, s: &CheckedStyle) -> FontKey {
        let weight = s
            .text_get("font-weight")
            .and_then(font_weight)
            .unwrap_or(font.weight);
        let size = s
            .text_get("font-size")
            .and_then(|g| font_size_px(g, font.size))
            .filter(|&n| n > 0.0 && n < MAX_LENGTH)
            .unwrap_or(font.size);
        FontKey {
            family: font.family.clone(),
            size,
            weight,
        }
    }

    /// `measure.label`.
    fn label(
        &self,
        text: &str,
        font: &FontKey,
        max: f64,
        s: &CheckedStyle,
        kind: LabelType,
    ) -> MeasuredLabel {
        let bits = if s.text_get("font-style") == Some("italic") {
            style::ITALIC
        } else {
            0
        };
        let (text, markup) = match kind {
            Some(markdown) => {
                let src = label_source(text, markdown, self.always);
                (src.text, src.markup)
            }
            None => (
                text.replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;"),
                Default::default(),
            ),
        };
        layout_label(
            &text,
            font,
            max,
            &self.ctx.measurer,
            LabelOptions {
                markup,
                style: bits,
                keep_words: !self.ctx.units.cells,
                inline: Some(&self.ctx.inline),
            },
        )
    }
}

/// `blank`: a label that shows nothing.
fn blank(label: &MeasuredLabel) -> bool {
    label.lines.iter().all(|line| {
        line.iter()
            .all(|r| !r.is_box() && js_trim(&r.text).is_empty())
    })
}

/// The ends of every edge, by layout id.
fn ends_of(edges: &[EdgeView]) -> HashMap<&str, (&str, &str)> {
    edges
        .iter()
        .map(|e| (e.id.as_str(), (e.source.as_str(), e.target.as_str())))
        .collect()
}

/// `layoutUsecase`: measures the model, lays it out, places the notes, clips ends to ovals.
pub(crate) fn layout(model: &UsecaseModel, ctx: &RenderContext<'_>) -> Prepared {
    use crate::v13::core::config::ConfigExt;
    let uc = &model.uc;
    let section = ctx.config.get("usecase").and_then(Value::as_obj);
    let config = usecase_config(section);
    let own_curve = section.and_then(|s| s.get("curve")).and_then(Value::as_str);
    let curve = resolve_curve(&[own_curve], ctx.config.str("curve"), EdgeCurve::Curved);
    let family = ctx.theme.value("fontFamily");
    let base = FontKey {
        family: family.clone(),
        size: ctx.theme.number("fontSize"),
        weight: NORMAL,
    };
    let font_of = |f: &ConfigFont| FontKey {
        family: f.family.clone().unwrap_or_else(|| family.clone()),
        size: f.size,
        weight: f.weight,
    };
    let actor_font = font_of(&config.actor_font);
    let usecase_font = font_of(&config.usecase_font);
    let edge_font = FontKey {
        size: EDGE_FONT_SIZE,
        ..base.clone()
    };
    let m = Measure {
        ctx,
        always: ctx.config.flag("markdownAlwaysOn") == Some(true),
    };
    let mut styles = Styles {
        defs: &uc.class_defs,
        list: Vec::new(),
        index: HashMap::new(),
    };
    let units = ctx.units;
    let builder = &units.builder;
    let sizing = Sizing::new(&config, units, ctx.ascii.ascii);
    let quoted = |t: &str| format!("{}{t}{}", sizing.quotes.0, sizing.quotes.1);
    let wrap = sizing.wrap;
    let min_width = sizing.min_width;
    let boundary_of: HashMap<&str, usize> = uc
        .boundaries
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.as_str(), i))
        .collect();
    let parent_of = |b: &Option<String>| b.as_deref().and_then(|b| boundary_of.get(b).copied());
    let index_of: HashMap<&str, usize> = uc
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| !matches!(n.kind, NodeKind::Note { .. }))
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();

    let mut nodes: Vec<(String, NodeView)> = Vec::with_capacity(uc.nodes.len());
    // Mermaid 12's model holds the actors, the use cases, the notes, then the tables: the
    // graph's order.
    {
        for (i, n) in uc.nodes.iter().enumerate() {
            let kind_of = Some(n.label.markdown);
            let stereo = |font: &FontKey, s: &CheckedStyle| {
                n.stereotype
                    .as_ref()
                    .map(|t| m.label(&quoted(t), font, wrap, s, None))
            };
            let view = match &n.kind {
                NodeKind::Actor(_) => {
                    let st = styles.of(&n.style.classes, &n.style.declarations);
                    let s = &styles.list[st];
                    let font = m.font(&actor_font, s);
                    let label = m.label(&n.label.text, &font, wrap, s, kind_of);
                    let stereotype = stereo(&font, s);
                    let pad = sizing.actor_pad;
                    let glyph_top = pad;
                    let stereotype_top = glyph_top + sizing.glyph.1 + sizing.label_gap;
                    let label_top = stereotype_top
                        + stereotype
                            .as_ref()
                            .map_or(0.0, |s| s.height + sizing.stereotype_gap);
                    NodeView {
                        node: i,
                        width: js_max(
                            js_max(sizing.glyph.0, label.width),
                            stereotype.as_ref().map_or(0.0, |s| s.width),
                        ) + 2.0 * pad,
                        height: label_top + label.height + pad,
                        style: st,
                        font,
                        parent: parent_of(&n.boundary),
                        kind: ViewKind::Actor {
                            label,
                            stereotype,
                            glyph_top,
                            stereotype_top,
                            label_top,
                        },
                    }
                }
                NodeKind::Ellipse | NodeKind::Rectangle => {
                    let ellipse = matches!(n.kind, NodeKind::Ellipse);
                    let st = styles.of(&n.style.classes, &n.style.declarations);
                    let s = &styles.list[st];
                    let font = m.font(&usecase_font, s);
                    let label = m.label(&n.label.text, &font, wrap, s, kind_of);
                    let stereotype = stereo(&font, s);
                    let business = ellipse && n.business;
                    let stereotype_gap = if stereotype.is_some() && business {
                        sizing.business_gap
                    } else {
                        0.0
                    };
                    let lines = label.height
                        + stereotype
                            .as_ref()
                            .map_or(0.0, |s| s.height + stereotype_gap);
                    let block = Size {
                        width: js_max(
                            js_max(label.width, stereotype.as_ref().map_or(0.0, |s| s.width)),
                            min_width,
                        ),
                        height: js_max(lines, sizing.min_block_height),
                    };
                    let (px, py) = if ellipse {
                        sizing.oval_pad
                    } else {
                        sizing.rect_pad
                    };
                    NodeView {
                        node: i,
                        width: block.width + 2.0 * px,
                        height: block.height + 2.0 * py,
                        style: st,
                        font,
                        parent: parent_of(&n.boundary),
                        kind: ViewKind::UseCase {
                            ellipse,
                            label,
                            stereotype,
                            stereotype_gap,
                            block,
                        },
                    }
                }
                NodeKind::Note { target } => {
                    let Some(&target) = index_of.get(target.as_str()) else {
                        continue;
                    };
                    let st = styles.of(&[], &[]);
                    let s = &styles.list[st];
                    let font = m.font(&base, s);
                    let label = m.label(&n.label.text, &font, wrap, s, kind_of);
                    NodeView {
                        node: i,
                        width: js_max(label.width, min_width) + 2.0 * sizing.note_pad.0,
                        height: label.height + 2.0 * sizing.note_pad.1,
                        style: st,
                        font,
                        parent: None,
                        kind: ViewKind::Note { label, target },
                    }
                }
                NodeKind::Json { rows } => {
                    let st = styles.of(&n.style.classes, &n.style.declarations);
                    let s = &styles.list[st];
                    let font = m.font(&base, s);
                    let title = m.label(&n.id, &font, f64::INFINITY, s, None);
                    let cells: Vec<(MeasuredLabel, MeasuredLabel)> = rows
                        .iter()
                        .map(|r| {
                            (
                                m.label(&r.key, &font, sizing.cell_wrap, s, None),
                                m.label(&r.value, &font, sizing.cell_wrap, s, None),
                            )
                        })
                        .collect();
                    let (pad_x, pad_y) = sizing.json_pad;
                    let rule = sizing.json_rule;
                    let (mut keys, mut values) = (0.0, 0.0);
                    for (k, v) in &cells {
                        keys = js_max(keys, k.width);
                        values = js_max(values, v.width);
                    }
                    let key_width = keys + 2.0 * pad_x;
                    let title_width = js_max(title.width, min_width) + 2.0 * pad_x;
                    let inner = js_max(title_width, key_width + rule + values + 2.0 * pad_x);
                    let title_height = title.height + 2.0 * pad_y;
                    let mut top =
                        JSON_BORDER + title_height + if cells.is_empty() { 0.0 } else { rule };
                    let rows = cells
                        .into_iter()
                        .map(|(key, value)| {
                            let height = js_max(key.height, value.height) + 2.0 * pad_y;
                            let v = JsonRowView {
                                key,
                                value,
                                top,
                                height,
                            };
                            top += height;
                            v
                        })
                        .collect();
                    NodeView {
                        node: i,
                        width: inner + 2.0 * JSON_BORDER,
                        height: top + JSON_BORDER,
                        style: st,
                        font,
                        parent: None,
                        kind: ViewKind::Json {
                            title,
                            title_height,
                            key_width,
                            value_width: inner - key_width - rule,
                            rows,
                        },
                    }
                }
            };
            nodes.push((model.node_ast[i].clone(), view));
        }
    }

    let boundaries: Vec<BoundaryView> = uc
        .boundaries
        .iter()
        .map(|b| {
            let st = styles.of(&b.style.classes, &b.style.declarations);
            let s = &styles.list[st];
            let font = m.font(&base, s);
            let label = m.label(
                &b.label.text,
                &font,
                sizing.title_wrap,
                s,
                Some(b.label.markdown),
            );
            let tab = (b.package && sizing.tabs).then(|| Size {
                width: js_max(TAB_MIN, label.width + TAB_WIDTH_PAD),
                height: label.height + TAB_PAD,
            });
            BoundaryView {
                label,
                style: st,
                font,
                tab,
            }
        })
        .collect();

    let layout_id: HashMap<usize, &str> =
        nodes.iter().map(|(id, v)| (v.node, id.as_str())).collect();
    let mut edges: Vec<EdgeView> = Vec::with_capacity(uc.relationships.len());
    for (i, r) in uc.relationships.iter().enumerate() {
        let (Some(&s), Some(&t)) = (
            index_of.get(r.source.as_str()),
            index_of.get(r.target.as_str()),
        ) else {
            continue;
        };
        let (Some(source), Some(target)) = (layout_id.get(&s), layout_id.get(&t)) else {
            continue;
        };
        let st = styles.of(&r.style.classes, &r.style.declarations);
        let sty = &styles.list[st];
        let font = m.font(&edge_font, sty);
        let label = match r.kind {
            RelationshipKind::Include => {
                Some(m.label(&quoted("include"), &font, builder.edge_wrap, sty, None))
            }
            RelationshipKind::Extend => {
                Some(m.label(&quoted("extend"), &font, builder.edge_wrap, sty, None))
            }
            RelationshipKind::Association => r
                .label
                .as_ref()
                .filter(|l| !l.text.is_empty())
                .map(|l| m.label(&l.text, &font, builder.edge_wrap, sty, Some(l.markdown))),
            RelationshipKind::Generalization => None,
        };
        let (start, end) = match r.kind {
            RelationshipKind::Generalization => (MarkerType::None, MarkerType::Extension),
            RelationshipKind::Include | RelationshipKind::Extend => {
                (MarkerType::None, MarkerType::Point)
            }
            RelationshipKind::Association => (marker_of(r.start_marker), marker_of(r.end_marker)),
        };
        edges.push(EdgeView {
            id: model.rel_ast[i].clone(),
            relation: Some(i),
            note: None,
            source: source.to_string(),
            target: target.to_string(),
            dotted: matches!(r.kind, RelationshipKind::Include | RelationshipKind::Extend),
            start,
            end,
            style: st,
            label: label.filter(|l| !blank(l)),
            font,
        });
    }
    let plain = styles.of(&[], &[]);
    for (id, v) in &nodes {
        if let ViewKind::Note { target, .. } = v.kind {
            edges.push(EdgeView {
                id: format!("{id}-edge"),
                relation: None,
                note: Some(v.node),
                source: id.clone(),
                target: layout_id[&target].to_string(),
                dotted: true,
                start: MarkerType::None,
                end: MarkerType::None,
                style: plain,
                label: None,
                font: edge_font.clone(),
            });
        }
    }

    // The graph.
    let direction = match uc.direction {
        crate::flowchart::Direction::TopBottom => Dir::TB,
        crate::flowchart::Direction::BottomTop => Dir::BT,
        crate::flowchart::Direction::LeftRight => Dir::LR,
        crate::flowchart::Direction::RightLeft => Dir::RL,
    };
    let across = sideways(direction);
    let mut graph = LayoutGraph {
        direction,
        nodes: nodes
            .iter()
            .map(|(id, v)| LayoutNode {
                id: id.clone(),
                width: v.width,
                height: v.height,
                parent: v.parent.map(|b| model.boundary_ast[b].clone()),
                shape: Some(
                    match v.kind {
                        ViewKind::Actor { .. } => "actor",
                        ViewKind::UseCase { .. } => "usecase",
                        ViewKind::Note { .. } => "note",
                        ViewKind::Json { .. } => "json",
                    }
                    .to_string(),
                ),
                span: (v.is_oval() && !units.cells)
                    .then_some(if across { v.height } else { v.width } / 2.0),
                ..Default::default()
            })
            .collect(),
        groups: boundaries
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let titled = g.tab.is_some() || g.label.height > 0.0;
                LayoutGroup {
                    id: model.boundary_ast[i].clone(),
                    padding: Sides4 {
                        top: if titled {
                            sizing.frame.1
                        } else {
                            sizing.frame.0
                        },
                        right: sizing.frame.0,
                        bottom: sizing.frame.0,
                        left: sizing.frame.0,
                    },
                    title: match g.tab {
                        Some(t) => Some(t),
                        None => titled.then_some(Size {
                            width: g.label.width,
                            height: g.label.height,
                        }),
                    },
                    ..Default::default()
                }
            })
            .collect(),
        edges: edges
            .iter()
            .map(|e| {
                let min_len = e
                    .relation
                    .map_or(1.0, |r| uc.relationships[r].min_len as f64);
                labelled_edge(
                    builder,
                    &e.id,
                    &e.source,
                    &e.target,
                    e.label.as_ref().map(|l| Size {
                        width: l.width,
                        height: l.height,
                    }),
                    min_len,
                )
            })
            .collect(),
        spacing: LayoutSpacing {
            node: config.node_spacing,
            rank: config.rank_spacing,
            edge: builder.spacing.2,
        },
        diagram_padding: Some(config.diagram_padding),
        head_room: Some(builder.head_room),
        routing: Some(curve_routing(curve)),
        metrics: Some(units.engine),
        grid: units.grid,
        ..Default::default()
    };
    if units.cells {
        let px = |key: &str| match key {
            "nodeSpacing" => authored(config.node_spacing, 50.0),
            _ => authored(config.rank_spacing, 50.0),
        };
        (graph.spacing, graph.turned_spacing) = graph_spacing(units, direction, px, 0.0);
        graph.diagram_padding = Some(builder.diagram_padding);
        graph.routing = Some(EdgeRouting::Stepped);
    }
    let ids_by_name: HashMap<&str, &str> = nodes
        .iter()
        .filter(|(_, v)| !matches!(v.kind, ViewKind::Note { .. }))
        .map(|(id, v)| (uc.nodes[v.node].id.as_str(), id.as_str()))
        .collect();
    with_config_pins(&mut graph, ctx.config, |id| {
        vec![ids_by_name.get(id).map_or(id, |v| *v).to_string()]
    });
    let authored: HashMap<&str, &str> = ids_by_name
        .iter()
        .map(|(a, l)| (*l, *a))
        .chain(
            uc.boundaries
                .iter()
                .zip(&model.boundary_ast)
                .map(|(b, ast)| (ast.as_str(), b.id.as_str())),
        )
        .collect();
    with_placement_keys(&mut graph, ctx.config, |id| {
        authored.get(id).map(|s| s.to_string())
    });

    let title = model
        .title
        .as_deref()
        .map(js_trim)
        .filter(|t| !t.is_empty())
        .map(|t| m.label(t, &base, f64::INFINITY, &styles.list[plain], None));

    // The graph is well formed (unique, prefixed ids, finite sizes): the engine's input check
    // never fails on it, and an empty drawing stands in if it ever did.
    let engine = |g: &LayoutGraph| -> LayoutModel {
        if let Some(m) = crate::v13::layout::plugin_layout(ctx, g) {
            return m;
        }
        let run = |g: &LayoutGraph, _w: &mut Vec<LayoutWarning>| layered::layered(g);
        layout_titles(&run, g, &mut Vec::new()).unwrap_or_else(|_| LayoutModel {
            width: 0.0,
            height: 0.0,
            nodes: Default::default(),
            edges: Default::default(),
            groups: Default::default(),
            direction: g.direction,
        })
    };
    let mut laid = engine(&graph);
    // `placeNotes`.
    let first: std::collections::HashSet<String> = away(&edges, &laid).into_iter().collect();
    if !first.is_empty() {
        let mut turned = graph.clone();
        for e in &mut turned.edges {
            if first.contains(&e.id) {
                std::mem::swap(&mut e.source, &mut e.target);
            }
        }
        let relaid = engine(&turned);
        let mut again: Vec<EdgeView> = Vec::new();
        std::mem::swap(&mut again, &mut edges);
        for mut e in again {
            if first.contains(&e.id) {
                std::mem::swap(&mut e.source, &mut e.target);
            }
            edges.push(e);
        }
        if away(&edges, &relaid).len() < first.len() {
            laid = relaid;
            graph = turned;
        } else {
            for e in &mut edges {
                if first.contains(&e.id) {
                    std::mem::swap(&mut e.source, &mut e.target);
                }
            }
        }
    }
    if !units.cells {
        clip_to_outlines(&mut laid, &graph, &edges, &nodes);
    }
    Prepared {
        config,
        curve,
        nodes,
        boundaries,
        edges,
        styles: styles.list,
        title,
        layout: laid,
        index_of: index_of.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        graph,
    }
}

/// `SLACK`.
const SLACK: f64 = 0.5;

/// A box's sides `(x0, y0, x1, y1)`.
fn rect_of(x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
    (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0)
}

/// `away`: the note edges whose note is not beside its target (`noteProblems`).
fn away(edges: &[EdgeView], layout: &LayoutModel) -> Vec<String> {
    let mut out = Vec::new();
    let across = matches!(layout.direction, Dir::LR | Dir::RL);
    for e in edges {
        if e.note.is_none() {
            continue;
        }
        let id = e.id.strip_suffix("-edge").unwrap_or_default();
        let other = if e.source == id { &e.target } else { &e.source };
        let (Some(note), Some(target)) = (layout.nodes.get(id), layout.nodes.get(other)) else {
            continue;
        };
        let span = |r: (f64, f64, f64, f64)| if across { (r.0, r.2) } else { (r.1, r.3) };
        let (n0, n1) = span(rect_of(note.x, note.y, note.width, note.height));
        let (t0, t1) = span(rect_of(target.x, target.y, target.width, target.height));
        let gap = (n1.min(t1), n0.max(t0));
        let mut bad = false;
        for (node_id, b) in layout.nodes.iter() {
            if node_id == id || node_id == other {
                continue;
            }
            let r = rect_of(b.x, b.y, b.width, b.height);
            let (lo, hi) = span(r);
            if gap.0 < gap.1 && lo >= gap.0 - SLACK && hi <= gap.1 + SLACK {
                bad = true;
                break;
            }
            if clip_segment(
                (note.x, note.y),
                (target.x - note.x, target.y - note.y),
                (r.0 + SLACK, r.1 + SLACK, r.2 - SLACK, r.3 - SLACK),
            )
            .is_some()
            {
                bad = true;
                break;
            }
        }
        if bad {
            out.push(e.id.clone());
        }
    }
    out
}

/// An oval: centre and radii.
#[derive(Clone, Copy)]
struct Oval {
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
}

fn oval_level(o: Oval, x: f64, y: f64) -> f64 {
    let u = (x - o.cx) / o.rx;
    let v = (y - o.cy) / o.ry;
    u * u + v * v
}

/// `axisOf`: true for `h`.
fn axis_of(fx: f64, fy: f64, tx: f64, ty: f64) -> bool {
    (tx - fx).abs() >= (ty - fy).abs()
}

const NO_STEP: f64 = 1e-9;

/// `Cut`: points kept, the hit, whether it stepped.
struct Cut {
    keep: usize,
    hit: Option<(f64, f64)>,
    stepped: bool,
}

/// `cut`: `seq` read from the far end toward the clipped one.
fn cut(seq: &[RoutePoint], o: Oval) -> Option<Cut> {
    if !(o.rx > 0.0 && o.ry > 0.0 && o.rx.is_finite() && o.ry.is_finite()) || seq.is_empty() {
        return None;
    }
    let mut end = seq.len() - 1;
    while end > 0 && seq[end - 1].x == seq[end].x && seq[end - 1].y == seq[end].y {
        end -= 1;
    }
    let mut k = end as isize - 1;
    while k >= 0 && oval_level(o, seq[k as usize].x, seq[k as usize].y) < 1.0 {
        k -= 1;
    }
    if k < 0 {
        return None;
    }
    let k = k as usize;
    let (a, b) = (seq[k], seq[k + 1]);
    let u = (a.x - o.cx) / o.rx;
    let v = (a.y - o.cy) / o.ry;
    let du = (b.x - a.x) / o.rx;
    let dv = (b.y - a.y) / o.ry;
    let qa = du * du + dv * dv;
    let qb = 2.0 * (u * du + v * dv);
    let qc = u * u + v * v - 1.0;
    let disc = qb * qb - 4.0 * qa * qc;
    if disc >= 0.0 {
        let s = (-qb - disc.sqrt()) / (2.0 * qa);
        if s >= -NO_STEP {
            if s <= NO_STEP {
                return Some(Cut {
                    keep: k + 1,
                    hit: None,
                    stepped: false,
                });
            }
            return Some(Cut {
                keep: k + 1,
                hit: Some((a.x + s * (b.x - a.x), a.y + s * (b.y - a.y))),
                stepped: false,
            });
        }
    }
    let r = oval_level(o, b.x, b.y).sqrt();
    if r == 0.0 {
        return None;
    }
    Some(Cut {
        keep: k + 2,
        hit: Some((o.cx + (b.x - o.cx) / r, o.cy + (b.y - o.cy) / r)),
        stepped: true,
    })
}

/// `clipLast`.
fn clip_last(points: Vec<RoutePoint>, o: Oval) -> Vec<RoutePoint> {
    let Some(c) = cut(&points, o) else {
        return points;
    };
    let mut kept: Vec<RoutePoint> = points[..c.keep].to_vec();
    let Some((x, y)) = c.hit else { return kept };
    let from = kept[kept.len() - 1];
    let h = if c.stepped {
        axis_of(from.x, from.y, x, y)
    } else {
        points[c.keep].h
    };
    kept.push(RoutePoint { x, y, h });
    kept
}

/// `clipFirst`.
fn clip_first(points: Vec<RoutePoint>, o: Oval) -> Vec<RoutePoint> {
    let reversed: Vec<RoutePoint> = points.iter().rev().copied().collect();
    let Some(c) = cut(&reversed, o) else {
        return points;
    };
    let n = points.len();
    let mut kept: Vec<RoutePoint> = points[n - c.keep..].to_vec();
    if c.stepped {
        let (x, y) = c.hit.unwrap_or_default();
        let b = kept[0];
        let h = axis_of(x, y, b.x, b.y);
        kept[0].h = h;
        kept.insert(0, RoutePoint { x, y, h });
        return kept;
    }
    let first = n - c.keep;
    let Some((x, y)) = c.hit else {
        if kept.len() > 1 {
            kept[0].h = kept[1].h;
        }
        return kept;
    };
    let h = if first == 1 { points[0].h } else { kept[0].h };
    kept.insert(0, RoutePoint { x, y, h });
    kept
}

/// `clipToOvals`.
fn clip_to_ovals(model: &mut LayoutModel, edges: &[EdgeView], nodes: &[(String, NodeView)]) {
    let ovals: HashMap<&str, bool> = nodes
        .iter()
        .map(|(id, v)| (id.as_str(), v.is_oval()))
        .collect();
    let ends = ends_of(edges);
    let oval_of = |model: &LayoutModel, id: &str| -> Option<Oval> {
        if ovals.get(id) != Some(&true) {
            return None;
        }
        model.nodes.get(id).map(|n| Oval {
            cx: n.x,
            cy: n.y,
            rx: n.width / 2.0,
            ry: n.height / 2.0,
        })
    };
    let ids: Vec<String> = model.edges.iter().map(|(id, _)| id.to_string()).collect();
    for id in ids {
        let Some(&(s, t)) = ends.get(id.as_str()) else {
            continue;
        };
        let so = oval_of(model, s);
        let to = oval_of(model, t);
        let Some(edge) = model.edges.get_mut(&id) else {
            continue;
        };
        let mut points = std::mem::take(&mut edge.points);
        if let Some(o) = to {
            points = clip_last(points, o);
        }
        if let Some(o) = so {
            points = clip_first(points, o);
        }
        edge.points = points;
    }
}

/// `clipToOvals` and `endsOnActors`.
fn clip_to_outlines(
    laid: &mut LayoutModel,
    graph: &LayoutGraph,
    edges: &[EdgeView],
    nodes: &[(String, NodeView)],
) {
    clip_to_ovals(laid, edges, nodes);
    // `endsOnActors`.
    let ends = ends_of(edges);
    let measured: HashMap<&str, Size> = graph
        .nodes
        .iter()
        .map(|n| {
            (
                n.id.as_str(),
                Size {
                    width: n.width,
                    height: n.height,
                },
            )
        })
        .collect();
    let actors: HashMap<&str, bool> = nodes
        .iter()
        .map(|(id, v)| (id.as_str(), matches!(v.kind, ViewKind::Actor { .. })))
        .collect();
    ends_on_symbols(
        laid,
        |id| ends.get(id).map(|(s, t)| (s.to_string(), t.to_string())),
        |id, b| {
            if actors.get(id) != Some(&true) {
                return None;
            }
            let size = *measured.get(id)?;
            let frame = grown_box(
                size,
                Some(Size {
                    width: b.width,
                    height: b.height,
                }),
            );
            (frame.dx != 0.0 || frame.dy != 0.0).then(|| rect_polygon(size.width, size.height))
        },
    );
}
