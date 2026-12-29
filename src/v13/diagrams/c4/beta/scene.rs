//! The c4-beta layout: the model measured and laid out by core's `layered` engine, then placed
//! as the scene the classic painters draw (`beta/prepare.ts`, `beta/headers.ts`,
//! `beta/legend.ts` and `beta/scene.ts`). Text output lays the graph out in cells and reads the
//! engine's answer back in px (`beta/cells.ts`).

use std::collections::{HashMap, HashSet};

use super::super::layout::{
    fonts, layout_config, placed, shape_room, sized, BoundaryOut, C4Layout, Config, ElementOut,
    End, Fonts, LegendOut, LegendRowOut, Measured, Part, Placed, RelationOut, Texts, M, NORMAL,
};
use super::super::route::RouteKind;
use super::super::shapes::{shape_size, Form, Rect, ShapeRoom, Size as ShapeSize};
use super::paint::{keys_by_target, Keys};
use super::{section, Element, Kind, Model, Relation};
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::layered::layered;
use crate::v13::core::layout::types::{
    EdgeRouting, Heads, LayoutGraph, LayoutGroup, LayoutModel, LayoutNode, LayoutSpacing, Sides4,
    Size,
};
use crate::v13::core::layout::units::{UnitProfile, PX_BUILDER};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{js_max, js_min, js_number, js_round};
use crate::v13::core::text::measurer::Measurer;
use crate::v13::core::text::{style, FontKey};
use crate::v13::diagrams::c4::{self, C4Model};
use crate::v13::shared::config::readers::config_number;
use crate::v13::shared::layout::graph::{graph_spacing, group_padding, labelled_edge};

/// `C4_BETA_METRICS`.
const NODE_SPACING: f64 = 80.0;
const RANK_SPACING: f64 = 60.0;
const EDGE_SPACING: f64 = 20.0;
const ARROW_GAP: f64 = 2.0;
const HEAD_GAP: f64 = 16.0;
const HEAD_CLEAR: f64 = 4.0;
const LEGEND_GAP: f64 = 24.0;
const LEGEND_SWATCH: f64 = 12.0;
const LEGEND_SWATCH_GAP: f64 = 6.0;
const LEGEND_ROW_GAP: f64 = 6.0;
/// `cellTitleRows`: the rows above a text drawing that hold the title.
const CELL_TITLE_ROWS: f64 = 3.0;
/// `c4beta.diagramPadding`'s default.
const DIAGRAM_PADDING: f64 = 10.0;

/// A laid-out diagram: what the classic painters read of a model, and where it is.
pub(super) struct Scene {
    /// The boundaries, leaves and relations drawn, as a classic model holds them.
    pub model: C4Model,
    pub layout: C4Layout,
    /// The model's element behind each of `model.boundaries` and of `model.elements`.
    pub boundaries: Vec<usize>,
    pub leaves: Vec<usize>,
    pub legend: Vec<Entry>,
}

/// A legend row before it is measured: a kind of element, or a tag some item carries.
pub(super) enum Entry {
    Kind(Kind, bool),
    Tag(String),
}

struct Leaf {
    form: Form,
    sections: [Option<Measured>; 3],
    text_h: f64,
    size: ShapeSize,
}

struct Frame {
    header: [Option<Measured>; 3],
    head: f64,
}

enum Item {
    Leaf(Leaf),
    Frame(Frame),
}

struct Edge {
    label: Option<Measured>,
    techn: Option<Measured>,
}

struct Legend {
    title: Measured,
    rows: Vec<(Entry, Measured)>,
    width: f64,
    height: f64,
}

fn field(markdown: &[String], name: &str, value: &str) -> Part {
    c4::layout::field_text(markdown, name, Some(value)).unwrap_or(Part::Fixed(String::new()))
}

fn fixed(s: impl Into<String>) -> Part {
    Part::Fixed(s.into())
}

/// `stereotypeOf`: a leaf's type line; without the stereotype the technology alone.
fn stereotype(e: &Element, shown: bool) -> Vec<Part> {
    let techn = (!e.technology.is_empty())
        .then(|| field(&e.markdown, "technology", &e.technology))
        .filter(c4::layout::has_text);
    match (techn, shown) {
        (Some(t), true) => vec![fixed(format!("[{}: ", e.kind.name())), t, fixed("]")],
        (Some(t), false) => vec![fixed("["), t, fixed("]")],
        (None, true) => vec![fixed(format!("[{}]", e.kind.name()))],
        (None, false) => Vec::new(),
    }
}

/// `headerType`: `[technology]` and `xN`.
fn header_type(e: &Element) -> Vec<Part> {
    let mut parts = Vec::new();
    let techn = field(&e.markdown, "technology", &e.technology);
    if c4::layout::has_text(&techn) {
        parts.extend([fixed("["), techn, fixed("]")]);
    }
    if let Some(n) = &e.instances {
        let n = field(&e.markdown, "instances", n);
        if c4::layout::has_text(&n) {
            parts.push(fixed(if parts.is_empty() { "x" } else { " x" }));
            parts.push(n);
        }
    }
    parts
}

/// What the measuring reads.
struct Measuring<'c> {
    config: Config,
    fonts: Fonts,
    texts: Texts<'c>,
    room: ShapeRoom,
    show_stereotypes: bool,
    hidden: Vec<String>,
    person_wrap: Option<f64>,
}

impl Measuring<'_> {
    fn stereotype_shown(&self, kind: Kind) -> bool {
        self.show_stereotypes && !self.hidden.iter().any(|h| h == kind.word())
    }

    fn leaf(&self, e: &Element, cylinder: bool) -> Leaf {
        let c = &self.config;
        let font = self.fonts.element(e.kind.legacy(e.external()));
        let own = (e.kind == Kind::Person)
            .then_some(self.person_wrap)
            .flatten();
        let wrap_w = if c.wrap {
            js_max(
                own.unwrap_or(c.width - 2.0 * c.c4_shape_padding),
                M::MIN_WRAP_WIDTH,
            )
        } else {
            f64::INFINITY
        };
        let measure =
            |parts: &[Part], font: &FontKey, st: u32| self.texts.measure(parts, font, wrap_w, st);
        let sections = [
            measure(&[field(&e.markdown, "name", &e.name)], font, style::BOLD),
            measure(
                &stereotype(e, self.stereotype_shown(e.kind)),
                &sized(font, M::TYPE_SCALE),
                0,
            ),
            measure(
                &[field(&e.markdown, "description", &e.description)],
                &sized(font, M::DESCR_SCALE),
                0,
            ),
        ];
        let mut tw: f64 = 0.0;
        let mut text_h = 0.0;
        let mut count: f64 = 0.0;
        for m in sections.iter().flatten() {
            tw = js_max(tw, m.text.width);
            text_h += m.text.height;
            count += 1.0;
        }
        text_h += js_max(0.0, count - 1.0) * M::SECTION_GAP;
        let form = if cylinder {
            Form::Cyl
        } else if e.kind == Kind::Person {
            Form::Person
        } else {
            Form::Rounded
        };
        Leaf {
            form,
            size: shape_size(form, tw, text_h, &self.room),
            sections,
            text_h,
        }
    }

    fn frame(&self, e: &Element) -> Frame {
        let f = &self.fonts.boundary;
        let wrap_w = if self.config.wrap_all {
            self.config.width
        } else {
            f64::INFINITY
        };
        let at = |size: f64| FontKey {
            family: f.family.clone(),
            size,
            weight: f.weight,
        };
        let header = [
            self.texts.measure(
                &[field(&e.markdown, "name", &e.name)],
                &at(f.size + M::BOUNDARY_LABEL_GROW),
                wrap_w,
                style::BOLD,
            ),
            self.texts.measure(&header_type(e), f, wrap_w, 0),
            self.texts.measure(
                &[field(&e.markdown, "description", &e.description)],
                &at(js_max(M::MIN_FONT_SIZE, f.size - M::BOUNDARY_DESCR_SHRINK)),
                wrap_w,
                0,
            ),
        ];
        let mut height = 0.0;
        for (m, gap) in header.iter().zip(HEADER_GAPS) {
            if let Some(m) = m {
                height += gap + m.text.height;
            }
        }
        Frame {
            header,
            head: M::BOUNDARY_LABEL_TOP + height + HEAD_GAP,
        }
    }

    fn edge(&self, r: &Relation) -> Edge {
        let wrap_w = if self.config.wrap_all {
            M::WIDE
        } else {
            f64::INFINITY
        };
        let mut label = Vec::new();
        if let Some(step) = r.step {
            label.push(fixed(format!("{}. ", js_number(step))));
        }
        label.push(field(&r.markdown, "description", &r.description));
        let techn = field(&r.markdown, "technology", &r.technology);
        let techn = if c4::layout::has_text(&techn) {
            vec![fixed("["), techn, fixed("]")]
        } else {
            Vec::new()
        };
        let font = &self.fonts.message;
        Edge {
            label: self.texts.measure(&label, font, wrap_w, style::BOLD),
            techn: self.texts.measure(&techn, font, wrap_w, style::ITALIC),
        }
    }

    /// `measureLegend`: none when no row can be measured.
    fn legend(&self, entries: Vec<Entry>) -> Option<Legend> {
        let left = |m: Option<Measured>| {
            m.map(|mut m| {
                m.text.left = true;
                m
            })
        };
        let title = left(self.texts.measure(
            &[fixed("Legend")],
            &self.fonts.boundary,
            f64::INFINITY,
            style::BOLD,
        ))?;
        let mut rows = Vec::new();
        for entry in entries {
            let text = match &entry {
                Entry::Kind(k, true) => format!("External {}", k.name()),
                Entry::Kind(k, false) => k.name().to_string(),
                Entry::Tag(t) => t.clone(),
            };
            let m = self
                .texts
                .measure(&[fixed(text)], &self.fonts.message, f64::INFINITY, 0);
            if let Some(m) = left(m) {
                rows.push((entry, m));
            }
        }
        if rows.is_empty() {
            return None;
        }
        let mut widest = f64::NEG_INFINITY;
        let mut height = title.text.height;
        for (_, m) in &rows {
            widest = js_max(widest, m.text.width);
            height = height + LEGEND_ROW_GAP + js_max(LEGEND_SWATCH, m.text.height);
        }
        Some(Legend {
            width: js_max(title.text.width, LEGEND_SWATCH + LEGEND_SWATCH_GAP + widest),
            title,
            rows,
            height,
        })
    }
}

const HEADER_GAPS: [f64; 3] = [0.0, M::BOUNDARY_TYPE_GAP, M::BOUNDARY_DESCR_GAP];

/// `legendEntries`: the kinds drawn as shapes, then the tags with a colour some item carries.
fn legend_entries(model: &Model, keys: &HashMap<&str, Keys>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    if !model.legend {
        return out;
    }
    for e in model.elements.iter().filter(|e| !e.boundary) {
        let external = e.external();
        if !out
            .iter()
            .any(|r| matches!(r, Entry::Kind(k, x) if *k == e.kind && *x == external))
        {
            out.push(Entry::Kind(e.kind, external));
        }
    }
    let used: HashSet<&str> = model
        .elements
        .iter()
        .flat_map(|e| &e.tags)
        .chain(model.relations.iter().flat_map(|r| &r.tags))
        .map(String::as_str)
        .collect();
    let mut seen = HashSet::new();
    for s in &model.styles {
        let target = s.target.as_str();
        if !used.contains(target) || !seen.insert(target) {
            continue;
        }
        let coloured = keys
            .get(target)
            .is_some_and(|k| matches!(k.fill, Some(Some(_))) || matches!(k.stroke, Some(Some(_))));
        if coloured {
            out.push(Entry::Tag(target.to_string()));
        }
    }
    out
}

/// `labelBlock`: the two texts stacked, without the room round them.
fn label_block(e: &Edge) -> Option<Size> {
    if e.label.is_none() && e.techn.is_none() {
        return None;
    }
    let w = |m: &Option<Measured>| m.as_ref().map_or(0.0, |m| m.text.width);
    let h = |m: &Option<Measured>| m.as_ref().map_or(0.0, |m| m.text.height);
    Some(Size {
        width: js_max(w(&e.label), w(&e.techn)),
        height: h(&e.label) + h(&e.techn),
    })
}

/// `pxGraph`.
fn graph_of(model: &Model, items: &[Item], edges: &[Edge], pad: f64, margin: f64) -> LayoutGraph {
    let mut nodes = Vec::new();
    let mut groups = Vec::new();
    for (e, item) in model.elements.iter().zip(items) {
        let parent = e.parent.map(|p| model.elements[p].id.clone());
        match item {
            Item::Frame(f) => groups.push(LayoutGroup {
                id: e.id.clone(),
                parent,
                padding: Sides4 {
                    top: M::BOUNDARY_LABEL_TOP,
                    right: pad,
                    bottom: pad,
                    left: pad,
                },
                title: Some(Size {
                    width: header_width(f),
                    height: f.head - M::BOUNDARY_LABEL_TOP,
                }),
                ..Default::default()
            }),
            Item::Leaf(l) => nodes.push(LayoutNode {
                id: e.id.clone(),
                parent,
                width: l.size.w,
                height: l.size.h,
                ..Default::default()
            }),
        }
    }
    LayoutGraph {
        direction: model.direction,
        nodes,
        groups,
        edges: model
            .relations
            .iter()
            .zip(edges)
            .enumerate()
            .map(|(i, (r, e))| {
                let id = format!("rel:{i}");
                let mut edge = labelled_edge(&PX_BUILDER, &id, &r.from, &r.to, label_block(e), 1.0);
                if r.start || !r.end {
                    edge.heads = Some(Heads {
                        source: r.start,
                        target: r.end,
                    });
                }
                edge
            })
            .collect(),
        spacing: LayoutSpacing {
            node: NODE_SPACING,
            rank: RANK_SPACING,
            edge: EDGE_SPACING,
        },
        routing: Some(EdgeRouting::Stepped),
        head_room: Some(M::ARROW + ARROW_GAP),
        diagram_padding: Some(margin),
        ..Default::default()
    }
}

/// `cellGraph`: the graph on the character grid. A boundary's label sits on its top border, and
/// the rows of its type and description are padding above its content.
fn cell_graph(
    model: &Model,
    items: &[Item],
    edges: &[Edge],
    units: &UnitProfile,
    available_width: Option<f64>,
) -> LayoutGraph {
    let (sx, sy) = units.px_per_unit;
    let b = &units.builder;
    let mut nodes = Vec::new();
    let mut groups = Vec::new();
    for (e, item) in model.elements.iter().zip(items) {
        let parent = e.parent.map(|p| model.elements[p].id.clone());
        match item {
            Item::Frame(f) => {
                let [label, below @ ..] = &f.header;
                let rows: usize = below.iter().flatten().map(|m| m.text.lines.len()).sum();
                groups.push(LayoutGroup {
                    id: e.id.clone(),
                    parent,
                    padding: group_padding(b, true, rows as f64),
                    title: Some(Size {
                        width: js_round(header_width(f) / sx),
                        height: if label.is_some() { 1.0 } else { 0.0 },
                    }),
                    ..Default::default()
                });
            }
            Item::Leaf(l) => nodes.push(LayoutNode {
                id: e.id.clone(),
                parent,
                width: js_round(l.size.w / sx),
                height: js_round(l.size.h / sy),
                ..Default::default()
            }),
        }
    }
    let length = |key: &str| match key {
        "nodeSpacing" => Some(NODE_SPACING),
        _ => Some(RANK_SPACING),
    };
    let (spacing, turned_spacing) = graph_spacing(units, model.direction, length, 0.0);
    LayoutGraph {
        direction: model.direction,
        nodes,
        groups,
        edges: model
            .relations
            .iter()
            .zip(edges)
            .enumerate()
            .map(|(i, (r, e))| {
                let block = label_block(e).map(|s| Size {
                    width: js_round(s.width / sx),
                    height: js_round(s.height / sy),
                });
                labelled_edge(b, &format!("rel:{i}"), &r.from, &r.to, block, 1.0)
            })
            .collect(),
        spacing,
        turned_spacing,
        routing: Some(EdgeRouting::Stepped),
        head_room: Some(b.head_room),
        diagram_padding: Some(b.diagram_padding),
        metrics: Some(units.engine),
        grid: units.grid,
        available_width,
        ..Default::default()
    }
}

/// `laidInPx`: the engine's answer in cells, read in px: boxes from their first cell's edge,
/// route points at the corner of their cell.
fn laid_in_px(laid: &mut LayoutModel, (sx, sy): (f64, f64)) {
    let ids: Vec<String> = laid.nodes.iter().map(|(id, _)| id.to_string()).collect();
    for id in ids {
        if let Some(n) = laid.nodes.get_mut(&id) {
            (n.x, n.y) = ((n.x + 0.5) * sx, (n.y + 0.5) * sy);
            (n.width, n.height) = (n.width * sx, n.height * sy);
        }
    }
    let ids: Vec<String> = laid.groups.iter().map(|(id, _)| id.to_string()).collect();
    for id in ids {
        if let Some(g) = laid.groups.get_mut(&id) {
            (g.x, g.y) = ((g.x + 0.5) * sx, (g.y + 0.5) * sy);
            (g.width, g.height) = (g.width * sx, g.height * sy);
        }
    }
    let ids: Vec<String> = laid.edges.iter().map(|(id, _)| id.to_string()).collect();
    for id in ids {
        if let Some(e) = laid.edges.get_mut(&id) {
            for p in &mut e.points {
                (p.x, p.y) = (p.x * sx, p.y * sy);
            }
            if let Some(l) = &mut e.label {
                (l.x, l.y) = ((l.x + 0.5) * sx, (l.y + 0.5) * sy);
            }
        }
    }
}

fn header_width(f: &Frame) -> f64 {
    f.header
        .iter()
        .flatten()
        .fold(0.0, |w, m| js_max(w, m.text.width))
}

/// `prepareC4Beta`, the engine, then `placeC4Beta`.
pub(super) fn layout(model: &Model, ctx: &RenderContext<'_>) -> Scene {
    let own = section(ctx.config);
    let get = |key: &str| own.and_then(|m| m.get(key));
    let units = ctx.units;
    let mut config = layout_config(ctx.config);
    if units.cells {
        config = config.in_cells(units);
    }
    let family = ctx.theme.value("fontFamily");
    let m = Measuring {
        fonts: fonts(ctx.config, &family),
        room: shape_room(&config, ctx),
        texts: Texts {
            ctx,
            cells: units.cells.then(|| Measurer::cells_of(units.px_per_unit)),
            always: ctx.config.flag("markdownAlwaysOn") == Some(true),
        },
        config,
        show_stereotypes: !matches!(get("showStereotypes"), Some(Value::Bool(false))),
        hidden: match get("hideStereotypes") {
            Some(Value::Arr(list)) => list
                .iter()
                .filter_map(|v| match v {
                    Value::Str(s) => Some(s.to_string()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        },
        person_wrap: config_number(get("personWrappingWidth"), 0.0, f64::INFINITY, false),
    };
    let margin = if units.cells {
        units.builder.diagram_padding
    } else {
        config_number(get("diagramPadding"), 0.0, f64::INFINITY, false).unwrap_or(DIAGRAM_PADDING)
    };
    let keys = keys_by_target(model);
    let cylinder: HashSet<&str> = model
        .styles
        .iter()
        .filter(|s| s.entries.iter().any(|(k, _)| k == "shape"))
        .map(|s| s.target.as_str())
        .collect();
    let items: Vec<Item> = model
        .elements
        .iter()
        .map(|e| {
            if e.boundary {
                Item::Frame(m.frame(e))
            } else {
                let cyl = cylinder.contains(e.kind.word())
                    || e.tags.iter().any(|t| cylinder.contains(t.as_str()));
                Item::Leaf(m.leaf(e, cyl))
            }
        })
        .collect();
    let edges: Vec<Edge> = model.relations.iter().map(|r| m.edge(r)).collect();
    let graph = if units.cells {
        cell_graph(model, &items, &edges, units, ctx.available_width())
    } else {
        graph_of(model, &items, &edges, m.config.c4_shape_margin, margin)
    };
    // An input the engine refuses (Mermaid 13 fails the render) lays out nothing.
    let mut laid = layered(&graph).unwrap_or_default();
    if units.cells {
        laid_in_px(&mut laid, units.px_per_unit);
    }
    let title = model.title.as_ref().and_then(|t| {
        m.texts.measure(
            &[field(&[], "title", t)],
            &FontKey {
                family: family.clone(),
                size: M::TITLE_FONT_SIZE,
                weight: NORMAL,
            },
            f64::INFINITY,
            0,
        )
    });
    let legend = if units.cells {
        None
    } else {
        m.legend(legend_entries(model, &keys))
    };
    let (patch, scale) = (units.builder.label_patch, units.px_per_unit);
    let frame = Canvas {
        margin,
        title_row: if units.cells {
            CELL_TITLE_ROWS * scale.1
        } else {
            M::TITLE_ROW
        },
        label_room: (patch.0 * scale.0, patch.1 * scale.1),
        labels_wrap: m.config.wrap_all,
    };
    place(model, &items, &edges, &laid, title, legend, &frame)
}

/// What the placing reads of the profile and the config.
struct Canvas {
    margin: f64,
    title_row: f64,
    /// The room a relation's label box adds to its text (`labelRoomOf`).
    label_room: (f64, f64),
    labels_wrap: bool,
}

/// `segmentSpan`: the stretch of x where the segment p-q lies within the band.
fn segment_span(p: (f64, f64), q: (f64, f64), y0: f64, y1: f64) -> Option<(f64, f64)> {
    if p.1 == q.1 {
        return (p.1 >= y0 && p.1 <= y1).then(|| (js_min(p.0, q.0), js_max(p.0, q.0)));
    }
    let ta = (y0 - p.1) / (q.1 - p.1);
    let tb = (y1 - p.1) / (q.1 - p.1);
    let lo = js_max(0.0, js_min(ta, tb));
    let hi = js_min(1.0, js_max(ta, tb));
    if lo > hi {
        return None;
    }
    let xa = p.0 + (q.0 - p.0) * lo;
    let xb = p.0 + (q.0 - p.0) * hi;
    Some((js_min(xa, xb), js_max(xa, xb)))
}

/// `blockedStretches` of the band `y0`..`y1`, sorted.
fn blocked_stretches(relations: &[RelationOut], y0: f64, y1: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for r in relations {
        for s in r.points.windows(2) {
            out.extend(segment_span(s[0], s[1], y0, y1));
        }
    }
    for b in relations.iter().filter_map(|r| r.label_box.as_ref()) {
        if b.y < y1 && b.y + b.height > y0 {
            out.push((b.x, b.x + b.width));
        }
    }
    for s in &mut out {
        *s = (s.0 - HEAD_CLEAR, s.1 + HEAD_CLEAR);
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// `headerCentre`: `preferred` when it is clear, else the clear centre nearest it.
fn header_centre(lo: f64, hi: f64, width: f64, blocked: &[(f64, f64)], preferred: f64) -> f64 {
    let mut best: Option<f64> = None;
    let mut gap = |a: f64, b: f64| {
        if b - a < width {
            return;
        }
        let centre = js_min(js_max(preferred, a + width / 2.0), b - width / 2.0);
        if best.is_none_or(|b| (centre - preferred).abs() < (b - preferred).abs()) {
            best = Some(centre);
        }
    };
    let mut from = lo;
    for &(a, b) in blocked {
        if a > from {
            gap(from, js_min(a, hi));
        }
        from = js_max(from, b);
    }
    if from < hi {
        gap(from, hi);
    }
    best.unwrap_or(preferred)
}

fn rect_of(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x: x - width / 2.0,
        y: y - height / 2.0,
        width,
        height,
    }
}

/// `extent`: everything drawn in the engine's frame, as x0, y0, x1, y1.
fn extent(
    edges: &[Edge],
    laid: &LayoutModel,
    items: &[Item],
    model: &Model,
    room: (f64, f64),
) -> [f64; 4] {
    let mut e = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut any = false;
    let mut add = |x0: f64, y0: f64, x1: f64, y1: f64| {
        any = true;
        e = [
            js_min(e[0], x0),
            js_min(e[1], y0),
            js_max(e[2], x1),
            js_max(e[3], y1),
        ];
    };
    let mut add_rect = |r: Rect| add(r.x, r.y, r.x + r.width, r.y + r.height);
    for (el, item) in model.elements.iter().zip(items) {
        match item {
            Item::Frame(_) => {
                if let Some(g) = laid.groups.get(&el.id) {
                    add_rect(rect_of(g.x, g.y, g.width, g.height));
                }
            }
            Item::Leaf(_) => {
                if let Some(n) = laid.nodes.get(&el.id) {
                    add_rect(rect_of(n.x, n.y, n.width, n.height));
                }
            }
        }
    }
    for (i, edge) in edges.iter().enumerate() {
        let Some(l) = laid.edges.get(&format!("rel:{i}")) else {
            continue;
        };
        for p in &l.points {
            add_rect(Rect {
                x: p.x,
                y: p.y,
                width: 0.0,
                height: 0.0,
            });
        }
        if let (Some(at), Some(b)) = (&l.label, label_block(edge)) {
            let (w, h) = (b.width + room.0, b.height + room.1);
            add_rect(rect_of(at.x, at.y, w, h));
        }
    }
    if any {
        e
    } else {
        [0.0; 4]
    }
}

/// `endAt`: an arrowhead at `at` points the way `from` leads to it.
fn end_at(at: (f64, f64), from: (f64, f64)) -> End {
    let d = crate::fdlibm::hypot(at.0 - from.0, at.1 - from.1);
    let (dx, dy) = if d == 0.0 {
        (0.0, 0.0)
    } else {
        ((at.0 - from.0) / d, (at.1 - from.1) / d)
    };
    End {
        x: at.0,
        y: at.1,
        dx,
        dy,
    }
}

/// `corners`: points on the line between their neighbours are dropped.
fn corners(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let n = points.len();
    (0..n)
        .filter(|&i| {
            if i == 0 || i + 1 == n {
                return true;
            }
            let (a, q, b) = (points[i - 1], points[i], points[i + 1]);
            (q.0 - a.0) * (b.1 - q.1) - (q.1 - a.1) * (b.0 - q.0) != 0.0
        })
        .map(|i| points[i])
        .collect()
}

fn relation_out(
    index: usize,
    r: &Relation,
    edge: &Edge,
    laid: &LayoutModel,
    (ox, oy): (f64, f64),
    room: (f64, f64),
) -> Option<RelationOut> {
    let e = laid.edges.get(&format!("rel:{index}"))?;
    if e.points.len() < 2 {
        return None;
    }
    let moved: Vec<(f64, f64)> = e.points.iter().map(|q| (q.x + ox, q.y + oy)).collect();
    let points = corners(&moved);
    let n = points.len();
    let (mut label, mut techn, mut label_box) = (None, None, None);
    if let (Some(at), Some(block)) = (&e.label, label_block(edge)) {
        let (w, h) = (block.width + room.0, block.height + room.1);
        let mut b = rect_of(at.x, at.y, w, h);
        b.x += ox;
        b.y += oy;
        let put = |m: &Option<Measured>, y: f64| {
            m.as_ref()
                .map(|m| placed(m, b.x + (b.width - m.text.width) / 2.0, y))
        };
        let top = b.y + room.1 / 2.0;
        label = put(&edge.label, top);
        techn = put(
            &edge.techn,
            top + edge.label.as_ref().map_or(0.0, |m| m.text.height),
        );
        label_box = Some(b);
    }
    Some(RelationOut {
        index,
        kind: if n == 2 {
            RouteKind::Line
        } else {
            RouteKind::Bent
        },
        controls: None,
        start: end_at(points[0], points[1]),
        end: end_at(points[n - 1], points[n - 2]),
        points,
        start_arrow: r.start,
        end_arrow: r.end,
        label,
        techn,
        label_box,
    })
}

/// `placeC4Beta`.
fn place(
    model: &Model,
    items: &[Item],
    edges: &[Edge],
    laid: &LayoutModel,
    title: Option<Measured>,
    legend: Option<Legend>,
    canvas: &Canvas,
) -> Scene {
    let (margin, room) = (canvas.margin, canvas.label_room);
    let [x0, y0, x1, y1] = extent(edges, laid, items, model, room);
    let content_w = js_max(
        js_max(x1 - x0, title.as_ref().map_or(0.0, |t| t.text.width)),
        legend.as_ref().map_or(0.0, |l| l.width),
    );
    let title_row = if title.is_some() {
        canvas.title_row
    } else {
        0.0
    };
    let shift = (
        margin - x0 + (content_w - (x1 - x0)) / 2.0,
        margin + title_row - y0,
    );
    let title = title.map(|t| {
        placed(
            &t,
            margin + (content_w - t.text.width) / 2.0,
            margin + (title_row - t.text.height) / 2.0,
        )
    });
    let relations: Vec<RelationOut> = model
        .relations
        .iter()
        .zip(edges)
        .enumerate()
        .filter_map(|(i, (r, e))| relation_out(i, r, e, laid, shift, room))
        .collect();
    let mut scene = Scene {
        model: C4Model {
            elements: Vec::new(),
            boundaries: Vec::new(),
            relations: model.relations.iter().map(classic_relation).collect(),
            shape_in_row: None,
            boundary_in_row: None,
            direction: None,
            title: None,
            acc_title: model.acc_title.clone(),
            acc_descr: model.acc_descr.clone(),
            dynamic: false,
        },
        layout: C4Layout {
            width: 0.0,
            height: 0.0,
            title,
            boundaries: Vec::new(),
            elements: Vec::new(),
            relations: Vec::new(),
            labels_wrap: canvas.labels_wrap,
            legend: None,
        },
        boundaries: Vec::new(),
        leaves: Vec::new(),
        legend: Vec::new(),
    };
    for (i, (e, item)) in model.elements.iter().zip(items).enumerate() {
        match item {
            Item::Frame(f) => {
                let Some(g) = laid.groups.get(&e.id) else {
                    continue;
                };
                let rect = moved(rect_of(g.x, g.y, g.width, g.height), shift);
                scene.layout.boundaries.push(boundary_out(
                    scene.boundaries.len(),
                    f,
                    rect,
                    &relations,
                ));
                scene.boundaries.push(i);
                scene.model.boundaries.push(c4::Boundary {
                    ast: e.ast.clone(),
                    alias: e.id.clone(),
                    node_kind: None,
                    parent: -1,
                    direction: None,
                    f: c4::Fields::default(),
                });
            }
            Item::Leaf(l) => {
                let Some(n) = laid.nodes.get(&e.id) else {
                    continue;
                };
                let rect = moved(rect_of(n.x, n.y, n.width, n.height), shift);
                scene
                    .layout
                    .elements
                    .push(element_out(scene.leaves.len(), l, rect));
                scene.leaves.push(i);
                scene.model.elements.push(c4::Element {
                    ast: e.ast.clone(),
                    alias: e.id.clone(),
                    kind: e.kind.legacy(e.external()),
                    parent: -1,
                    f: c4::Fields::default(),
                });
            }
        }
    }
    let content_h = y1 - y0;
    let mut legend_row = 0.0;
    if let Some(l) = legend {
        legend_row = LEGEND_GAP + l.height;
        let y = margin + title_row + content_h + LEGEND_GAP;
        let (out, entries) = place_legend(l, margin, y);
        scene.layout.legend = Some(out);
        scene.legend = entries;
    }
    scene.layout.relations = relations;
    scene.layout.width = content_w + 2.0 * margin;
    scene.layout.height = title_row + content_h + legend_row + 2.0 * margin;
    scene
}

fn moved(r: Rect, (ox, oy): (f64, f64)) -> Rect {
    Rect {
        x: r.x + ox,
        y: r.y + oy,
        ..r
    }
}

fn classic_relation(r: &Relation) -> c4::Relation {
    c4::Relation {
        ast: r.ast.clone(),
        kind: match (r.start, r.end) {
            (false, _) => "rel",
            (true, true) => "birel",
            (true, false) => "rel_b",
        }
        .to_string(),
        from: r.from.clone(),
        to: r.to.clone(),
        ..Default::default()
    }
}

/// `leafOut`.
fn element_out(index: usize, l: &Leaf, rect: Rect) -> ElementOut {
    let centre = rect.x + rect.width / 2.0 + l.size.dx;
    let mut y = rect.y + rect.height / 2.0 + l.size.dy - l.text_h / 2.0;
    let [name, ty, descr] = l.sections.each_ref().map(|s| {
        s.as_ref().map(|m| {
            let out = placed(m, centre - m.text.width / 2.0, y);
            y += m.text.height + M::SECTION_GAP;
            out
        })
    });
    ElementOut {
        index,
        shape: l.form,
        rect,
        name,
        ty,
        descr,
    }
}

/// `boundaryOut`: the header slides along the band to stay clear of the relations.
fn boundary_out(index: usize, f: &Frame, rect: Rect, relations: &[RelationOut]) -> BoundaryOut {
    let top = rect.y + M::BOUNDARY_LABEL_TOP;
    let centre = header_centre(
        rect.x + M::BOUNDARY_HEAD_PAD_X,
        rect.x + rect.width - M::BOUNDARY_HEAD_PAD_X,
        header_width(f),
        &blocked_stretches(relations, top, rect.y + f.head - HEAD_GAP),
        rect.x + rect.width / 2.0,
    );
    let mut y = top;
    let mut out = [None, None, None];
    for ((slot, m), gap) in out.iter_mut().zip(&f.header).zip(HEADER_GAPS) {
        if let Some(m) = m {
            y += gap;
            *slot = Some(placed(m, centre - m.text.width / 2.0, y));
            y += m.text.height;
        }
    }
    let [label, ty, descr]: [Option<Placed>; 3] = out;
    BoundaryOut {
        index,
        rect,
        label,
        ty,
        descr,
        head: f.head,
    }
}

/// `placeLegend`: the legend with its top-left corner at (x, y).
fn place_legend(l: Legend, x: f64, y: f64) -> (LegendOut, Vec<Entry>) {
    let mut top = y + l.title.text.height;
    let mut entries = Vec::new();
    let mut rows = Vec::new();
    for (entry, m) in l.rows {
        top += LEGEND_ROW_GAP;
        let h = js_max(LEGEND_SWATCH, m.text.height);
        rows.push(LegendRowOut {
            swatch: Rect {
                x,
                y: top + (h - LEGEND_SWATCH) / 2.0,
                width: LEGEND_SWATCH,
                height: LEGEND_SWATCH,
            },
            label: placed(
                &m,
                x + LEGEND_SWATCH + LEGEND_SWATCH_GAP,
                top + (h - m.text.height) / 2.0,
            ),
        });
        entries.push(entry);
        top += h;
    }
    let title = placed(&l.title, x, y);
    (LegendOut { title, rows }, entries)
}
